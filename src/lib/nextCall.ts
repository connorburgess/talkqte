import {
  useCallback,
  useEffect,
  useLayoutEffect,
  useMemo,
  useRef,
  useState,
} from 'react';
import {
  clearNextCall,
  failure,
  fromMarkedLine,
  listNextCall,
  setNextCallChoice,
  type CommitmentRecord,
  type LooseEndCitation,
  type NextCallChoice,
  type NextCallGone,
  type NextCallListing,
  type NextCallRow,
} from './meetingHistory';
import type { Snapshot } from './types';

/** An open question on the checklist beside a call, as Rust last read it. */
export interface ChecklistQuestion {
  /** The choice it came from: series, meeting and line. Never its words. */
  key: string;
  seriesId: string;
  seriesName: string;
  meetingTitle: string;
  meetingStartedAtMs: number;
  text: string;
  citation: LooseEndCitation;
  /** The person's own "covered in this call". In memory only. */
  checked: boolean;
}

/** A confirmed commitment on the checklist, as Rust last read it. `checked`
 * is the person's own "covered in this call" and never closes it. */
export interface ChecklistCommitment {
  key: string;
  record: CommitmentRecord;
  /** The series whose page it was ticked on, if any. */
  seriesId?: string;
  checked: boolean;
}

/** The Rust-assigned identity; never a name or the wording. */
export function commitmentKey({ id }: Pick<CommitmentRecord, 'id'>): string {
  return `${id.meetingId}:${id.notesRevision}:${id.actionId}`;
}

export function questionKey(
  seriesId: string,
  meetingId: string,
  lineNumber: number,
): string {
  return `q:${seriesId}:${meetingId}:${lineNumber}`;
}

export function choiceKey(choice: NextCallChoice): string {
  return choice.kind === 'question'
    ? questionKey(choice.seriesId, choice.meetingId, choice.lineNumber)
    : commitmentKey(choice);
}

/** What a checklist row sends to tick or untick itself: IDs and numbers. */
export function questionChoice(item: ChecklistQuestion): NextCallChoice {
  return {
    kind: 'question',
    seriesId: item.seriesId,
    meetingId: item.citation.meetingId,
    meetingRevision: item.citation.revision,
    lineNumber: item.citation.lineNumber,
  };
}

export function commitmentChoice(
  record: Pick<CommitmentRecord, 'id'>,
  seriesId?: string,
): NextCallChoice {
  return {
    kind: 'commitment',
    id: record.id,
    ...(seriesId ? { seriesId } : {}),
  };
}

const rowKey = (row: NextCallRow) =>
  row.kind === 'question'
    ? questionKey(
        row.seriesId,
        row.item.citation.meetingId,
        row.item.citation.lineNumber,
      )
    : commitmentKey(row.record);

/** Whether both are the same row. A question's key is its place, so after an
 * edit another question can have it. */
const sameRow = (one: NextCallRow, other: NextCallRow) =>
  one.kind !== 'question' ||
  other.kind !== 'question' ||
  one.item.text === other.item.text;

const NO_GONE: NextCallGone = {
  notesChanged: 0,
  lineChanged: 0,
  closed: 0,
  removed: 0,
  unavailable: 0,
};
const REASONS = Object.keys(NO_GONE) as (keyof NextCallGone)[];

export const NEXT_CALL_UNREADABLE =
  'Loose ends couldn’t be read, so none are shown.';
export const NEXT_CALL_NOT_SAVED = 'That could not be saved. Try again.';
/** Said when a call ended while its rows could not be read. */
export const NEXT_CALL_KEPT =
  'Loose ends couldn’t be read when the call ended, so they stay for your next call.';
const NEXT_CALL_UNCOVERED = 'What you covered is not ticked any more.';

const said = (
  count: number,
  one: string,
  many: (count: number) => string,
): string => (count === 1 ? one : count > 1 ? many(count) : '');

/** The lines that say a row left. None holds a title, name or quote. */
export const leftList = {
  questionNotes: (count: number) =>
    said(
      count,
      'An open question left this list. Its notes changed.',
      (n) => `${n} open questions left this list. Their notes changed.`,
    ),
  commitmentNotes: (count: number) =>
    said(
      count,
      'A commitment left this list. Its notes changed, so it needs confirming again.',
      (n) =>
        `${n} commitments left this list. Their notes changed, so they need confirming again.`,
    ),
  choiceNotes: (count: number) =>
    said(
      count,
      'A choice left this list. Its notes changed.',
      (n) => `${n} choices left this list. Their notes changed.`,
    ),
  line: (count: number) =>
    said(
      count,
      'A commitment left this list. Its line changed, so its words are no longer shown. It is in its meeting, where it can be removed.',
      (n) =>
        `${n} commitments left this list. Their lines changed, so their words are no longer shown. They are in their meetings, where they can be removed.`,
    ),
  closed: (count: number) =>
    said(
      count,
      'A commitment left this list. It was closed.',
      (n) => `${n} commitments left this list. They were closed.`,
    ),
  deleted: (count: number) =>
    said(
      count,
      'A commitment left this list. It or its meeting was deleted.',
      (n) =>
        `${n} commitments left this list. They or their meetings were deleted.`,
    ),
  questionGone: (count: number) =>
    said(
      count,
      'An open question left this list. Its meeting was deleted or its series changed.',
      (n) =>
        `${n} open questions left this list. Their meeting was deleted or their series changed.`,
    ),
  commitmentGone: (count: number) =>
    said(
      count,
      'A commitment left this list. Its meeting was deleted or its series changed.',
      (n) =>
        `${n} commitments left this list. Their meeting was deleted or their series changed.`,
    ),
  unavailable: (count: number) =>
    said(
      count,
      'A choice is not shown because its meeting couldn’t be read.',
      (n) =>
        `${n} choices are not shown because their meetings couldn’t be read.`,
    ),
};

/** Says what left. `fresh` is what Rust counted and the person has not been
 * told yet; `vanished` is the rows of the answer before that this one does
 * not have and the person did not take off. Rust counts by reason and never
 * says which, so a kind is named only where the rows that vanished leave no
 * doubt about it. */
export function leftNotice(
  fresh: NextCallGone,
  vanished: NextCallRow[],
): string {
  let left = [...vanished];
  const take = (count: number, fits: (row: NextCallRow) => boolean) => {
    const taken: NextCallRow[] = [];
    left = left.filter((row) => {
      if (taken.length >= count || !fits(row)) return true;
      taken.push(row);
      return false;
    });
    return taken;
  };
  const isQuestion = (row: NextCallRow) => row.kind === 'question';
  const isCommitment = (row: NextCallRow) => row.kind === 'commitment';
  const fromNotes = (row: NextCallRow) =>
    row.kind === 'commitment' && !fromMarkedLine(row.record);

  take(
    fresh.lineChanged,
    (row) => row.kind === 'commitment' && fromMarkedLine(row.record),
  );
  take(fresh.closed, isCommitment);
  const questions = left.filter(isQuestion).length;
  const commitments = left.filter(fromNotes).length;
  const notes = fresh.notesChanged;
  let changed: string[];
  if (notes > 0 && notes === questions + commitments) {
    changed = [
      leftList.questionNotes(questions),
      leftList.commitmentNotes(commitments),
    ];
    take(notes, (row) => isQuestion(row) || fromNotes(row));
  } else if (notes > 0 && commitments === 0 && questions >= notes) {
    changed = [leftList.questionNotes(notes)];
    take(notes, isQuestion);
  } else if (notes > 0 && questions === 0 && commitments >= notes) {
    changed = [leftList.commitmentNotes(notes)];
    take(notes, fromNotes);
  } else {
    changed = [leftList.choiceNotes(notes)];
    take(notes, (row) => isQuestion(row) || fromNotes(row));
  }
  take(fresh.unavailable, () => true);
  take(fresh.removed, isCommitment);
  // What is left was counted under no reason: its meeting was deleted, or
  // the series it was ticked under no longer holds it.
  const gone = left.filter(isQuestion).length;
  const under = left.filter(
    (row) => row.kind === 'commitment' && row.seriesId,
  ).length;
  const deleted = left.length - gone - under;
  return [
    ...changed,
    leftList.line(fresh.lineChanged),
    leftList.closed(fresh.closed),
    leftList.deleted(fresh.removed + deleted),
    leftList.questionGone(gone),
    leftList.commitmentGone(under),
    leftList.unavailable(fresh.unavailable),
  ]
    .filter(Boolean)
    .join(' ');
}

/** What is chosen for the next call, held as the last answer Rust gave.
 *
 * A row is only ever what `list_next_call` just read: none is built from a
 * stored choice, from memory or from an earlier read. Reads are numbered, and
 * an answer is used only if it is the newest read issued. Every write raises
 * the number before it starts and reads again afterwards, so a read that
 * began before a write is never shown as new.
 *
 * The tick that means "covered in this call" is in memory only, keyed by the
 * choice, dropped when the session ends and never sent anywhere. */
export function useNextCall({
  state,
  historyRevision,
  shown,
}: {
  state: Pick<Snapshot, 'live' | 'status' | 'session'> | null;
  historyRevision: number;
  /** The checklist is on screen. */
  shown: boolean;
}) {
  const session =
    state?.live && (state.status === 'running' || state.status === 'paused')
      ? state.session
      : null;
  const place = shown ? `shown:${session ?? ''}` : null;

  const [rows, setRows] = useState<NextCallRow[]>([]);
  const [covered, setCovered] = useState<ReadonlySet<string>>(new Set());
  const coveredNow = useRef(covered);
  coveredNow.current = covered;
  const [notice, setNotice] = useState('');
  const [busy, setBusy] = useState<ReadonlySet<string>>(new Set());
  /** The place the last used read was issued for. */
  const [checkedFor, setCheckedFor] = useState<string | null>(null);
  /** The saved history the last used read was issued for. */
  const [readFor, setReadFor] = useState(-1);

  const issued = useRef(0);
  const queue = useRef<Promise<unknown>>(Promise.resolve());
  const alive = useRef(true);
  const now = useRef({ place, historyRevision });
  now.current = { place, historyRevision };
  /** The rows of the last answer, for telling what vanished since. With the
   * checklist off screen, also those that left and were not told yet. */
  const answered = useRef<NextCallRow[]>([]);
  /** Keys the person took off themselves; their going is not news. */
  const takenOff = useRef(new Set<string>());
  /** Counts the person has been told and that may still be stored. */
  const told = useRef<NextCallGone>(NO_GONE);
  /** Whether anything is stored, as far as the last answer says. */
  const stored = useRef<'none' | 'some' | 'unknown'>('unknown');
  const writing = useRef(new Set<string>());
  /** Whether any row is on show, for saying that a read took them away. */
  const onShow = useRef(false);
  const lastSession = useRef<string | null | undefined>(undefined);
  /** Writes queued or out. */
  const waiting = useRef(0);
  /** A write is out; its own read follows it. */
  const running = useRef(false);
  /** The clear at Stop is queued or out. */
  const ending = useRef(false);

  useEffect(() => {
    alive.current = true;
    return () => {
      alive.current = false;
    };
  }, []);

  // Leaving the checklist spends its check, so coming back reads again.
  useLayoutEffect(() => {
    if (place === null) setCheckedFor(null);
  }, [place]);

  /** The newest `read`, for `write`, which is declared before it. */
  const readAgain = useRef<(sweep: boolean) => Promise<void>>(async () => {});
  const write = useCallback(function write<T>(
    run: () => Promise<T>,
    sweep = true,
  ): Promise<T> {
    waiting.current += 1;
    const result = queue.current.then(async () => {
      // A read that began before this write is not used, whenever its
      // answer comes, and none begins while it is out: either could show
      // what the write did before this page knows whose doing it was.
      issued.current += 1;
      running.current = true;
      try {
        return await run();
      } finally {
        running.current = false;
        waiting.current -= 1;
        await readAgain.current(sweep);
      }
    });
    queue.current = result.then(
      () => {},
      () => {},
    );
    return result;
  }, []);

  const accept = useCallback(
    (
      answer: NextCallListing,
      at: { place: string | null; historyRevision: number },
      sweep: boolean,
    ) => {
      const found = new Map(answer.rows.map((row) => [rowKey(row), row]));
      const replaced: NextCallRow[] = [];
      const vanished = answered.current.filter((row) => {
        const key = rowKey(row);
        const is = found.get(key);
        if (is && !sameRow(is, row)) replaced.push(row);
        return is ? !sameRow(is, row) : !takenOff.current.has(key);
      });
      takenOff.current.clear();
      // With no row left, on screen or off, none stays for the next call.
      if (!answer.rows.length)
        setNotice((now) => (now.startsWith(NEXT_CALL_KEPT) ? '' : now));
      if (at.place === null) {
        // Nobody can see the checklist, so nothing is said and nothing is
        // removed: what left is held, and the read on opening tells it all.
        answered.current = [...vanished, ...answer.rows];
        stored.current =
          answered.current.length ||
          REASONS.some((reason) => answer.gone[reason] > 0)
            ? 'some'
            : 'none';
        onShow.current = answer.rows.length > 0;
        setRows(answer.rows);
        setReadFor(at.historyRevision);
        return;
      }
      const before = told.current;
      const fresh = { ...NO_GONE };
      for (const reason of REASONS)
        fresh[reason] = Math.max(
          0,
          answer.gone[reason] - Math.min(before[reason], answer.gone[reason]),
        );
      told.current = { ...answer.gone };
      answered.current = answer.rows;
      stored.current =
        answer.rows.length || REASONS.some((reason) => answer.gone[reason] > 0)
          ? 'some'
          : 'none';
      onShow.current = answer.rows.length > 0;
      setRows(answer.rows);
      // A tick goes with its row: one that left takes its tick with it.
      setCovered((ticks) => {
        const kept = new Set([...ticks].filter((key) => found.has(key)));
        return kept.size === ticks.size ? ticks : kept;
      });
      setCheckedFor(at.place);
      setReadFor(at.historyRevision);
      // A choice that took the place of one from earlier notes took its
      // entry too, so Rust does not count the one that left.
      const message = leftNotice(
        { ...fresh, notesChanged: fresh.notesChanged + replaced.length },
        vanished,
      );
      setNotice((earlier) => {
        if (!message) return earlier === NEXT_CALL_UNREADABLE ? '' : earlier;
        return earlier.startsWith(NEXT_CALL_KEPT)
          ? `${earlier} ${message}`
          : message;
      });
      // Told once: what leads to no row is removed now, in one command. A
      // choice that command keeps (its meeting may read again) is counted
      // at every read; it is remembered as told and asks for no other clear.
      const news = REASONS.some((reason) => fresh[reason] > 0);
      const leftover = REASONS.some(
        (reason) => reason !== 'unavailable' && answer.gone[reason] > 0,
      );
      if (sweep && (news || leftover))
        void write(async () => {
          const cleared = await clearNextCall(true);
          told.current = {
            ...NO_GONE,
            unavailable: Math.max(
              0,
              answer.gone.unavailable - cleared.gone.unavailable,
            ),
          };
        }, false).catch(() => {});
    },
    [write],
  );

  const read = useCallback(
    async (sweep = true) => {
      // A write reads when it is done, so nothing is missed. Before the
      // clear at Stop is, any read would put the ended call's rows back.
      if (running.current || ending.current) return;
      const mine = ++issued.current;
      const at = now.current;
      let answer: NextCallListing | null;
      try {
        answer = await listNextCall();
      } catch {
        answer = null;
      }
      if (mine !== issued.current || !alive.current) return;
      if (answer?.availability === 'on') return accept(answer, at, sweep);
      // Nothing was read, so nothing is shown. Nothing was removed either:
      // the rows are back with the next read that answers.
      if (stored.current !== 'none') stored.current = 'unknown';
      if (onShow.current) setNotice(NEXT_CALL_UNREADABLE);
      onShow.current = false;
      setRows([]);
      setCheckedFor(at.place);
      setReadFor(at.historyRevision);
    },
    [accept],
  );
  readAgain.current = read;

  useEffect(() => {
    const was = lastSession.current;
    lastSession.current = session;
    if (was !== undefined && was !== null && was !== session) {
      // The session ended. Its rows and ticks go now, and the stored list is
      // emptied by a command of its own: nothing that saves the meeting
      // sends it or waits for it. If it fails the rows are back for the next
      // session, read again, and nothing is said.
      const had = answered.current.length > 0;
      answered.current = [];
      takenOff.current.clear();
      told.current = NO_GONE;
      onShow.current = false;
      setRows([]);
      setCovered(new Set());
      // With nothing stored and no write on its way there is nothing to
      // empty, and a Stop sends no command for this list at all.
      if (stored.current === 'none' && waiting.current === 0) return;
      if (stored.current === 'unknown') {
        // The last read failed, so none of these rows was on screen and
        // none is offered after Stop. They are kept, and that is said: rows
        // covered before the failure come back without their tick.
        if (had)
          setNotice(
            coveredNow.current.size
              ? `${NEXT_CALL_KEPT} ${NEXT_CALL_UNCOVERED}`
              : NEXT_CALL_KEPT,
          );
        void read();
        return;
      }
      stored.current = 'unknown';
      // Until it answers no read is started; a write that is still out has
      // already put aside any that was.
      ending.current = true;
      void write(() =>
        clearNextCall(false).finally(() => {
          ending.current = false;
        }),
      ).catch(() => {});
      return;
    }
    // With nothing stored, only this page's own writes can change that.
    if (stored.current !== 'none') void read();
  }, [historyRevision, place, session, read, write]);

  const set = useCallback(
    (choice: NextCallChoice, on: boolean): Promise<'done' | 'dropped'> => {
      const key = choiceKey(choice);
      // One press, one write: a second press on a row whose write is still
      // out does nothing.
      if (writing.current.has(key)) return Promise.resolve('dropped');
      writing.current.add(key);
      setBusy(new Set(writing.current));
      return write(async () => {
        await setNextCallChoice(choice, on);
        if (!on) takenOff.current.add(key);
        else {
          // Ticked now, so not covered: the key can be another question's.
          setCovered((ticks) => new Set([...ticks].filter((k) => k !== key)));
        }
      })
        .then(
          () => 'done' as const,
          (problem: unknown) => {
            throw failure(problem, NEXT_CALL_NOT_SAVED);
          },
        )
        .finally(() => {
          writing.current.delete(key);
          if (alive.current) setBusy(new Set(writing.current));
        });
    },
    [write],
  );

  const questions = useMemo<ChecklistQuestion[]>(
    () =>
      rows.flatMap((row) => {
        if (row.kind !== 'question') return [];
        const key = rowKey(row);
        return [
          {
            key,
            seriesId: row.seriesId,
            seriesName: row.seriesName,
            meetingTitle: row.meetingTitle,
            meetingStartedAtMs: row.meetingStartedAtMs,
            text: row.item.text,
            citation: row.item.citation,
            checked: covered.has(key),
          },
        ];
      }),
    [rows, covered],
  );
  const commitments = useMemo<ChecklistCommitment[]>(
    () =>
      rows.flatMap((row) => {
        if (row.kind !== 'commitment') return [];
        const key = rowKey(row);
        return [
          {
            key,
            record: row.record,
            ...(row.seriesId ? { seriesId: row.seriesId } : {}),
            checked: covered.has(key),
          },
        ];
      }),
    [rows, covered],
  );
  const chosen = useMemo(() => new Set(rows.map(rowKey)), [rows]);

  /** Takes a row off the list; a failure is said on the checklist. */
  const remove = useCallback(
    (choice: NextCallChoice) => {
      set(choice, false).catch((message: string) => setNotice(message));
    },
    [set],
  );
  const clear = useCallback(() => {
    const keys = answered.current.map(rowKey);
    write(async () => {
      await clearNextCall(false);
      for (const key of keys) takenOff.current.add(key);
      told.current = NO_GONE;
    }).catch((problem: unknown) =>
      setNotice(failure(problem, NEXT_CALL_NOT_SAVED)),
    );
  }, [write]);
  /** Ticks or unticks "covered in this call". Memory only. */
  const cover = useCallback(
    (key: string) =>
      setCovered((ticks) => {
        const next = new Set(ticks);
        if (!next.delete(key)) next.add(key);
        return next;
      }),
    [],
  );
  const dismiss = useCallback(() => setNotice(''), []);
  /** Reads again after something this page did that Rust may not announce. */
  const reread = useCallback(() => {
    if (stored.current !== 'none') void read();
  }, [read]);

  return {
    questions,
    commitments,
    /** Every row's key. */
    chosen,
    count: rows.length,
    /** Rows are held back until a read issued for this place has answered. */
    ready: rows.length === 0 || (place !== null && checkedFor === place),
    /** Saved history changed and the rows have not been read again yet. A
     * marked line's words are held back meanwhile: if the line changed, the
     * row leaves, and its old words are never shown as the line's. */
    unread: readFor !== historyRevision,
    notice,
    /** The rows whose write is still out. */
    busy,
    set,
    remove,
    clear,
    cover,
    dismiss,
    reread,
  };
}

export type NextCall = ReturnType<typeof useNextCall>;
