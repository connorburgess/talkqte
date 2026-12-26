import {
  useCallback,
  useEffect,
  useId,
  useLayoutEffect,
  useRef,
  useState,
  type MouseEvent,
} from 'react';
import { ArrowLeft, FileText, Unlink } from 'lucide-react';
import {
  addSeriesChange,
  failure,
  fromMarkedLine,
  meetingDate,
  PAIRED_ENTRY_CHANGED_MESSAGE,
  readMeetingSeriesLooseEnds,
  removeSeriesChange,
  SOURCE_UNVERIFIED_AFTER_DELETION_MESSAGE,
  unlinkMeetingFromSeries,
  verifyMeetingSeriesSources,
  type LooseEndCitation,
  type LooseEndItem,
  type LooseEndSection,
  type NextCallChoice,
  type SeriesChange,
  type SeriesLooseEnds,
  type SeriesMeetingEntry,
} from '../lib/meetingHistory';
import { primaryNoteSource, transcriptSources } from '../lib/commitments';
import {
  commitmentChoice,
  commitmentKey,
  NEXT_CALL_NOT_SAVED,
} from '../lib/nextCall';
import { dropHeldPresses } from '../lib/secondPress';
import { lineSpeaker } from '../lib/speakerMerges';
import { clockTime } from '../lib/types';
import { useBodyEscape } from '../lib/useBodyEscape';
import { useSavedMarks } from '../lib/wrapUp';
import type { CallChoice } from './CommitmentsView';
import { PairingBar, SeriesPairs } from './SeriesPairs';
import './meeting-commitments.css';
import './meeting-series.css';
import './saved-marks.css';

const SECTION_ORDER: { key: LooseEndSection; heading: string }[] = [
  { key: 'decisions', heading: 'Decisions' },
  { key: 'openQuestions', heading: 'Open questions' },
  { key: 'actionItems', heading: 'Action items' },
];

export interface NoteJumpTarget {
  meetingId: string;
  revision: number;
  lineNumber?: number;
  /** A line of the saved transcript, by its place. */
  transcriptLineIndex?: number;
}

const entryKey = ({ citation }: LooseEndItem) =>
  `${citation.meetingId}:${citation.revision}:${citation.lineNumber}`;
const questionPlace = (meetingId: string, lineNumber: number) =>
  `${meetingId}:${lineNumber}`;

function sameEntry(a: LooseEndCitation, b: LooseEndCitation) {
  return (
    a.meetingId === b.meetingId &&
    a.section === b.section &&
    a.lineNumber === b.lineNumber &&
    a.lineText === b.lineText
  );
}

/** A pair needs an entry from each of two meetings. */
function pairable({ meetings }: SeriesLooseEnds) {
  return meetings.filter(({ items }) => items.length > 0).length >= 2;
}

/** What the person is doing with pairs. It can hold words from the notes, so
 * it goes whenever the page drops what it read. */
interface Pairing {
  choosing: { first?: LooseEndItem } | null;
  removed: { sides?: [LooseEndCitation, LooseEndCitation] } | null;
  refused: string;
}

/** How long after a pair action moves the page a second click is ignored, and
 * how far from the first it can land and still be the same double click. */
const SETTLE_MS = 500;
const SAME_SPOT_PX = 24;

const NOT_PAIRING: Pairing = { choosing: null, removed: null, refused: '' };

/** What still holds after another read of the series. */
function pairingAfter(pairing: Pairing, fresh: SeriesLooseEnds): Pairing {
  const linked = new Set(fresh.meetings.map(({ meetingId }) => meetingId));
  const { choosing, removed } = pairing;
  const first = choosing?.first?.citation;
  const next = {
    ...pairing,
    removed: removed?.sides?.every((side) => linked.has(side.meetingId))
      ? removed
      : removed && {},
  };
  if (
    choosing &&
    (!pairable(fresh) ||
      (first &&
        !fresh.meetings.some(({ items }) =>
          items.some(({ citation }) => sameEntry(citation, first)),
        )))
  )
    return { ...next, choosing: null, refused: PAIRED_ENTRY_CHANGED_MESSAGE };
  return next;
}

/** A commitment's words. While a marked line's are held back they are not in
 * the page, and their space stays, so nothing below moves. */
function Wording({ held, children }: { held: boolean; children: string }) {
  const text = useRef<HTMLSpanElement>(null);
  const height = useRef(0);
  useLayoutEffect(() => {
    if (!held && text.current)
      height.current = text.current.getBoundingClientRect().height;
  });
  return (
    <span
      ref={text}
      className="series-item-text"
      style={held ? { minHeight: height.current } : undefined}
    >
      {children}
    </span>
  );
}

export function MeetingSeriesView({
  seriesId,
  refreshKey,
  onBack,
  onOpenMeetingNotes,
  onSeriesDissolved,
  onSeriesInvalidated,
  call,
}: {
  seriesId: string;
  refreshKey?: number;
  onBack: () => void;
  onOpenMeetingNotes: (target: NoteJumpTarget) => void;
  onSeriesDissolved: (seriesId: string, notice: string) => void;
  onSeriesInvalidated: (seriesId: string, message: string) => void;
  /** What is chosen for the next call, and the one way to change it. */
  call?: CallChoice;
}) {
  const id = useId();
  const [data, setData] = useState<SeriesLooseEnds | null>(null);
  const [loading, setLoading] = useState(true);
  const [busy, setBusy] = useState(false);
  const [error, setError] = useState('');
  const [invalidatedMessage, setInvalidatedMessage] = useState('');
  const [notice, setNotice] = useState('');
  /** `notice` says why a tick was refused; it stays in view. */
  const [refused, setRefused] = useState(false);
  const [pairing, setPairing] = useState(NOT_PAIRING);
  const [pairStatus, setPairStatus] = useState('');
  const page = useRef<HTMLDivElement>(null);
  /** Where focus goes once a render shows it, whichever read brings it. */
  const focusNext = useRef<string | null>(null);
  /** The last press: where it was (no place for a key), the row's box it was
   * on, if any, and what it did. */
  const press = useRef<{
    at: [number, number] | null;
    pick?: string;
    paired: boolean;
  }>({ at: null, paired: false });
  const settledAt = useRef(0);
  const readGenRef = useRef(0);
  // The saved history this page was read for. A marked line's words are held
  // back from the moment history changes until the series has been read
  // again: if the line changed, its commitment leaves, and its old words are
  // never shown as the line's.
  const [readFor, setReadFor] = useState<number | undefined>(refreshKey);
  const asked = useRef(refreshKey);
  asked.current = refreshKey;
  const dataRef = useRef<SeriesLooseEnds | null>(null);
  dataRef.current = data;
  const onSeriesInvalidatedRef = useRef(onSeriesInvalidated);
  onSeriesInvalidatedRef.current = onSeriesInvalidated;
  const backButton = useRef<HTMLButtonElement>(null);
  const errorBox = useRef<HTMLParagraphElement>(null);
  const firstMountRef = useRef(true);

  useLayoutEffect(() => {
    if (!focusNext.current) return;
    const target = page.current?.querySelector<HTMLElement>(focusNext.current);
    if (!target) return;
    focusNext.current = null;
    target.focus();
  });

  useLayoutEffect(() => {
    // Whatever a pair action changes, now or when its read arrives, can put
    // another button under the pointer.
    if (press.current.paired) settledAt.current = performance.now() + SETTLE_MS;
    // A refusal can leave nothing to pair, so no button to return to.
    if (
      pairing.refused &&
      document.activeElement === document.body &&
      !page.current?.querySelector('.series-pair-start')
    ) {
      focusNext.current = null;
      page.current?.querySelector<HTMLElement>('.series-pair-refused')?.focus();
    }
  }, [data, pairing]);

  /** Drops the second click of a double click, whatever is under it now, and
   * a key pressed twice. A press elsewhere is meant, so it always counts: a
   * key has no place, so there the row's box says which it was. What the
   * browser counts as one double click is dropped however late it is
   * handled; the clock is for presses it counts apart. */
  const dropSecondPress = (event: MouseEvent) => {
    const { at, pick: before } = press.current;
    const pick = (event.target as Element).closest<HTMLElement>('[data-pick]')
      ?.dataset.pick;
    // A key press reports no click count.
    const here: [number, number] | null = event.detail
      ? [event.clientX, event.clientY]
      : null;
    const same =
      at && here
        ? Math.hypot(at[0] - here[0], at[1] - here[1]) <= SAME_SPOT_PX
        : at === here && !(pick && before && pick !== before);
    if (same && (event.detail > 1 || performance.now() < settledAt.current)) {
      event.preventDefault();
      event.stopPropagation();
    } else if (!busy) {
      press.current = { at: here, pick, paired: false };
      settledAt.current = 0;
    }
  };

  const accept = useCallback((fresh: SeriesLooseEnds, history?: number) => {
    setData(fresh);
    setReadFor(history);
    setLoading(false);
    setPairing((now) => pairingAfter(now, fresh));
  }, []);

  /** Drops everything read, and every word held from it. */
  const discard = useCallback(
    (message: string) => {
      setData(null);
      setLoading(false);
      setNotice('');
      setPairing(NOT_PAIRING);
      setPairStatus('');
      focusNext.current = null;
      if (message === SOURCE_UNVERIFIED_AFTER_DELETION_MESSAGE) {
        setInvalidatedMessage(message);
        onSeriesInvalidatedRef.current(seriesId, message);
      } else {
        setError(message);
      }
      requestAnimationFrame(() => errorBox.current?.focus());
    },
    [seriesId],
  );

  const loadSeries = useCallback(
    async (focusBack: boolean) => {
      const gen = ++readGenRef.current;
      const history = asked.current;
      setLoading(true);
      setError('');
      setInvalidatedMessage('');
      try {
        const result = await readMeetingSeriesLooseEnds(seriesId);
        if (gen !== readGenRef.current) return;
        accept(result, history);
        if (focusBack) {
          requestAnimationFrame(() => backButton.current?.focus());
        }
      } catch (problem) {
        if (gen !== readGenRef.current) return;
        discard(failure(problem, 'That series could not be opened.'));
      }
    },
    [seriesId, accept, discard],
  );

  /** Reads again without taking the page away. False when it was dropped. */
  const refresh = async () => {
    const gen = ++readGenRef.current;
    const history = asked.current;
    try {
      const fresh = await readMeetingSeriesLooseEnds(seriesId);
      if (gen === readGenRef.current) accept(fresh, history);
      return true;
    } catch (problem) {
      if (gen !== readGenRef.current) return true;
      discard(failure(problem, 'That series could not be opened.'));
      return false;
    }
  };

  // Initial load when seriesId changes.
  useEffect(() => {
    firstMountRef.current = true;
    void loadSeries(true);
    return () => {
      ++readGenRef.current;
    };
  }, [seriesId, loadSeries]);

  // Revalidate provenance when history changes (e.g. deletion or edit in another flow).
  useEffect(() => {
    if (firstMountRef.current) {
      firstMountRef.current = false;
      return;
    }
    const current = dataRef.current;
    if (!current) return;
    const gen = ++readGenRef.current;
    const history = asked.current;
    void (async () => {
      try {
        await verifyMeetingSeriesSources(current.provenance);
        if (gen !== readGenRef.current) return;
        const fresh = await readMeetingSeriesLooseEnds(seriesId);
        if (gen !== readGenRef.current) return;
        accept(fresh, history);
      } catch (problem) {
        if (gen !== readGenRef.current) return;
        discard(failure(problem, SOURCE_UNVERIFIED_AFTER_DELETION_MESSAGE));
      }
    })();
  }, [refreshKey, seriesId, accept, discard]);

  const verifyBeforeAction = async (): Promise<boolean> => {
    const current = dataRef.current;
    if (!current) return false;
    try {
      await verifyMeetingSeriesSources(current.provenance);
      return true;
    } catch (problem) {
      discard(failure(problem, SOURCE_UNVERIFIED_AFTER_DELETION_MESSAGE));
      return false;
    }
  };

  const handleOpenNoteLine = async (
    entry: Pick<SeriesMeetingEntry, 'meetingId' | 'revision'>,
    lineNumber?: number,
    transcriptLineIndex?: number,
  ) => {
    if (busy) return;
    setBusy(true);
    try {
      const ok = await verifyBeforeAction();
      if (!ok) return;
      onOpenMeetingNotes({
        meetingId: entry.meetingId,
        revision: entry.revision,
        lineNumber,
        transcriptLineIndex,
      });
    } finally {
      setBusy(false);
    }
  };

  /** Ticks or unticks one row for the next call. The box changes when Rust
   * has stored it and this page has read the series again; nothing is shown
   * as ticked before that. A refusal reads the page again and says what
   * happened. One press makes one write: while it is out every other press
   * is dropped, and for a moment after it a second click in the same place,
   * or a repeated key, is dropped too. */
  const tick = async (choice: NextCallChoice, on: boolean, pick: string) => {
    if (busy || !call) return;
    press.current.paired = true;
    setBusy(true);
    setNotice('');
    setRefused(false);
    try {
      if ((await call.set(choice, on)) === 'done') await refresh();
    } catch (problem) {
      const message = failure(problem, NEXT_CALL_NOT_SAVED);
      if (await refresh()) {
        setNotice(message);
        setRefused(true);
        // What was read again can be another revision of the same row, drawn
        // as a new box: focus stays on it, or goes back if the row left.
        requestAnimationFrame(() => {
          if (document.activeElement !== document.body) return;
          (
            page.current?.querySelector<HTMLElement>(
              `[data-pick="${CSS.escape(pick)}"]`,
            ) ?? backButton.current
          )?.focus();
        });
      }
    } finally {
      setBusy(false);
    }
  };

  const startPairing = () => {
    if (busy) return;
    press.current.paired = true;
    focusNext.current = '.series-pairing-prompt';
    // The pairing bar takes the place where a refused tick is said.
    if (refused) setNotice('');
    setRefused(false);
    setPairStatus('');
    setPairing((now) => ({ ...now, choosing: {}, refused: '' }));
  };

  /** Escape is not a click, so what is pressed after it counts at once. */
  const cancelPairing = (clicked = false) => {
    if (busy || !pairing.choosing) return false;
    press.current.paired = clicked;
    if (!clicked) press.current.at = null;
    settledAt.current = 0;
    focusNext.current = '.series-pair-start';
    setPairStatus('');
    setPairing((now) => ({ ...now, choosing: null }));
    return true;
  };

  /** Keeps a pair, then shows it or says why it was refused. */
  const keepPair = async (sides: [LooseEndCitation, LooseEndCitation]) => {
    if (busy) return;
    const undoes = ({ removed }: Pairing) =>
      !!removed?.sides?.every((was) =>
        sides.some((side) => sameEntry(side, was)),
      );
    press.current.paired = true;
    setBusy(true);
    setPairStatus('');
    setPairing((now) => ({ ...now, refused: '' }));
    try {
      const added = await addSeriesChange(seriesId, sides);
      focusNext.current = `[data-pair="${added}"]`;
      if (!(await refresh())) return;
      setPairing((now) => ({
        ...now,
        choosing: null,
        removed: undoes(now) ? null : now.removed,
      }));
      setPairStatus('Paired.');
    } catch (problem) {
      const refused = failure(problem, 'Those entries could not be paired.');
      if (!(await refresh())) return;
      focusNext.current = '.series-pair-start';
      setPairing((now) => ({
        choosing: null,
        removed:
          refused === PAIRED_ENTRY_CHANGED_MESSAGE && undoes(now)
            ? null
            : now.removed,
        refused,
      }));
    } finally {
      setBusy(false);
    }
  };

  const chooseEntry = (item: LooseEndItem) => {
    if (busy) return;
    const first = pairing.choosing?.first;
    if (!first || sameEntry(first.citation, item.citation)) {
      press.current.paired = true;
      setPairing((now) => ({
        ...now,
        choosing: first ? {} : { first: item },
      }));
      setPairStatus(
        first
          ? 'Cleared. Choose an entry from one meeting.'
          : 'Chosen. Now choose an entry from another meeting.',
      );
      return;
    }
    void keepPair([first.citation, item.citation]);
  };

  const removePair = async (change: SeriesChange) => {
    if (busy) return;
    press.current.paired = true;
    setBusy(true);
    setPairStatus('');
    const [earlier, later] = change.sides;
    try {
      await removeSeriesChange(seriesId, change.id);
      // Only words that can still be checked can be paired again.
      const sides: Pairing['removed'] =
        earlier.item && later.item
          ? { sides: [earlier.item.citation, later.item.citation] }
          : {};
      focusNext.current = sides.sides
        ? '.series-pair-undo'
        : '.series-pair-removed';
      setPairing({ choosing: null, removed: sides, refused: '' });
      await refresh();
    } catch (problem) {
      const refused = failure(problem, 'That pair could not be removed.');
      setPairing((now) => ({ ...now, refused }));
    } finally {
      setBusy(false);
    }
  };

  useBodyEscape(!!pairing.choosing, () => cancelPairing());

  const handleUnlink = async (entry: SeriesMeetingEntry) => {
    if (busy) return;
    setBusy(true);
    setError('');
    setNotice('');
    setRefused(false);
    setPairing(NOT_PAIRING);
    setPairStatus('');
    const pairs = dataRef.current?.changes ?? [];
    const lost = pairs.filter(({ sides }) =>
      sides.some(({ meetingId }) => meetingId === entry.meetingId),
    ).length;
    // Rust removes what was ticked under this link in the unlink's own
    // write and counts none of it, so the count is taken here, before.
    const went = (count: number) =>
      count
        ? ` ${count} chosen for ${call?.live ? 'this call' : 'your next call'} went with it.`
        : '';
    const chosenHere = call?.under(seriesId, entry.meetingId) ?? 0;
    const chosenInSeries = call?.under(seriesId) ?? 0;
    const at = data?.meetings.indexOf(entry) ?? 0;
    try {
      const surviving = await unlinkMeetingFromSeries(
        seriesId,
        entry.meetingId,
      );
      if (surviving === null) {
        onSeriesDissolved(
          seriesId,
          `Series dissolved after unlinking.${
            pairs.length === 1
              ? ' Its pair was removed.'
              : pairs.length
                ? ' Its pairs were removed.'
                : ''
          }${went(chosenInSeries)} The meeting was not changed.`,
        );
        return;
      }
      setNotice(
        `Unlinked from series.${
          lost === 1
            ? ' 1 pair that used it was removed.'
            : lost
              ? ` ${lost} pairs that used it were removed.`
              : ''
        }${went(chosenHere)} The meeting was not changed.`,
      );
      // Its card is gone with the pressed button. Focus goes to the title of
      // the one now in its place, where a key does nothing.
      const next = Math.min(at, (data?.meetings.length ?? 0) - 2);
      focusNext.current = `.series-meeting-card:nth-of-type(${next + 1}) h2`;
      await loadSeries(false);
    } catch (problem) {
      const message = failure(problem, 'That meeting could not be unlinked.');
      if (message === SOURCE_UNVERIFIED_AFTER_DELETION_MESSAGE) {
        discard(message);
      } else {
        setError(message);
        requestAnimationFrame(() => errorBox.current?.focus());
      }
    } finally {
      setBusy(false);
    }
  };

  const { choosing } = pairing;
  const first = choosing?.first;

  const bring = call?.live ? 'Bring to this call' : 'Bring to next call';
  const chosenQuestions = new Set(
    data?.chosen.questions.map(({ meetingId, lineNumber }) =>
      questionPlace(meetingId, lineNumber),
    ),
  );
  const chosenCommitments = new Set(
    data?.chosen.commitments.map((id) => commitmentKey({ id })),
  );
  // The last meeting is the first of the series read: the latest start.
  const last = data?.meetings[0];
  const [marksAsked, setMarksAsked] = useState(0);
  const saved = useSavedMarks(last?.meetingId, (refreshKey ?? 0) + marksAsked);
  // Marks are another read. They show only beside the revision the series
  // was read at; when the two differ, the older of the two is read again,
  // once.
  const marksCurrent =
    !!last && !!saved.meeting && saved.meeting.revision === last.revision;
  const rereadFor = useRef('');
  useEffect(() => {
    if (!last || !saved.meeting || saved.meeting.id !== last.meetingId) return;
    if (saved.meeting.revision === last.revision) return;
    const pair = `${last.meetingId}:${last.revision}:${saved.meeting.revision}`;
    if (rereadFor.current === pair) return;
    rereadFor.current = pair;
    if (saved.meeting.revision < last.revision) setMarksAsked((n) => n + 1);
    else void refresh();
  });

  return (
    <div
      ref={page}
      className="history series-view"
      onClickCapture={dropSecondPress}
      onKeyDown={(event) => {
        dropHeldPresses(event);
        if (event.key !== 'Escape' || event.nativeEvent.isComposing) return;
        if (cancelPairing()) event.preventDefault();
      }}
    >
      <div className="history-detail-bar">
        <button
          ref={backButton}
          type="button"
          className="secondary-button"
          disabled={busy}
          onClick={onBack}
        >
          <ArrowLeft size={16} aria-hidden="true" />
          Back to meetings
        </button>
        {!!call?.count && !invalidatedMessage && (
          <button
            type="button"
            className="secondary-button"
            onClick={call.onOpen}
          >
            Open Loose ends in notebook ({call.count})
          </button>
        )}
      </div>

      <p
        className={
          !notice
            ? 'visually-hidden'
            : `history-help${refused ? ' series-refused' : ''}`
        }
        role="status"
      >
        {notice}
      </p>
      <p className="visually-hidden" role="status">
        {pairStatus}
      </p>

      {invalidatedMessage ? (
        <div
          className="history-load-error"
          role="alert"
          ref={errorBox as React.RefObject<HTMLDivElement>}
          tabIndex={-1}
        >
          <p>{invalidatedMessage}</p>
          <div className="history-actions">
            <button type="button" className="secondary-button" onClick={onBack}>
              Back to meetings
            </button>
          </div>
        </div>
      ) : error ? (
        <div className="history-load-error" role="alert">
          <p ref={errorBox} tabIndex={-1}>
            {error}
          </p>
          <div className="history-actions">
            <button
              type="button"
              className="secondary-button"
              onClick={() => void loadSeries(false)}
            >
              Try again
            </button>
            <button type="button" className="secondary-button" onClick={onBack}>
              Back to meetings
            </button>
          </div>
        </div>
      ) : loading || !data ? (
        <p className="history-help" role="status">
          Reading linked meetings…
        </p>
      ) : (
        <>
          <header className="history-detail-head">
            <p className="series-kicker">Since last time</p>
            <h1>{data.series.name}</h1>
          </header>

          {data.commitments.length > 0 && (
            <section
              className="history-section series-commitments"
              aria-labelledby={`${id}-commitments`}
            >
              <h2 id={`${id}-commitments`}>
                Open commitments ({data.commitments.length})
              </h2>
              {call && <p className="series-pick-heading">{bring}</p>}
              <ul className="series-item-list">
                {data.commitments.map((record) => {
                  const key = commitmentKey(record);
                  const { owner, due, text } = record.correction;
                  // Held back while the series is read again; see
                  // `readFor`. The words are not in the page at all
                  // meanwhile, so nothing can name a control by them.
                  const held = fromMarkedLine(record) && readFor !== refreshKey;
                  const wording = text ?? (held ? '' : record.quotedText);
                  const line = primaryNoteSource(record.sources)?.lineNumber;
                  const [spoken] = fromMarkedLine(record)
                    ? transcriptSources(record.sources)
                    : [];
                  const meeting = {
                    meetingId: record.id.meetingId,
                    revision: record.meetingRevision,
                  };
                  return (
                    <li key={key} className="series-item-row">
                      <div className="series-item-main">
                        {call && (
                          <label className="series-item-pick">
                            <input
                              type="checkbox"
                              checked={chosenCommitments.has(key)}
                              data-pick={key}
                              aria-disabled={busy}
                              aria-label={
                                wording ? `${bring}: ${wording}` : bring
                              }
                              onChange={() =>
                                void tick(
                                  commitmentChoice(record, seriesId),
                                  !chosenCommitments.has(key),
                                  key,
                                )
                              }
                            />
                            <span className="visually-hidden">{bring}</span>
                          </label>
                        )}
                        <div className="series-commitment-text">
                          <Wording held={!wording}>{wording}</Wording>
                          {(owner || due) && (
                            <span className="commitment-badges">
                              {owner && (
                                <span className="commitment-meta-chip">
                                  <span className="commitment-meta-label">
                                    Owner
                                  </span>{' '}
                                  <span>{owner}</span>
                                </span>
                              )}
                              {due && (
                                <span className="commitment-meta-chip">
                                  <span className="commitment-meta-label">
                                    Due
                                  </span>{' '}
                                  <span>{due}</span>
                                </span>
                              )}
                            </span>
                          )}
                          <span className="series-commitment-source">
                            {record.meetingTitle} ·{' '}
                            {meetingDate(record.meetingStartedAtMs)}
                          </span>
                        </div>
                      </div>
                      <div className="series-item-controls">
                        {line !== undefined && (
                          <button
                            type="button"
                            className="series-note-cite"
                            disabled={busy}
                            aria-label={`Open saved note line ${line} in ${record.meetingTitle}`}
                            onClick={() =>
                              void handleOpenNoteLine(meeting, line)
                            }
                          >
                            Saved note · line {line}
                          </button>
                        )}
                        {spoken && (
                          <button
                            type="button"
                            className="series-note-cite"
                            disabled={busy}
                            aria-label={`Transcript ${clockTime(spoken.atMs)}, ${record.meetingTitle}`}
                            onClick={() =>
                              void handleOpenNoteLine(
                                meeting,
                                undefined,
                                spoken.lineIndex,
                              )
                            }
                          >
                            Transcript {clockTime(spoken.atMs)}
                          </button>
                        )}
                      </div>
                    </li>
                  );
                })}
              </ul>
            </section>
          )}

          {choosing ? (
            <PairingBar
              first={first}
              firstMeeting={
                data.meetings.find(
                  ({ meetingId }) => meetingId === first?.citation.meetingId,
                )?.title
              }
              busy={busy}
              onCancel={() => cancelPairing(true)}
            />
          ) : (
            <SeriesPairs
              changes={data.changes}
              meetings={data.meetings}
              canPair={pairable(data)}
              busy={busy}
              removed={pairing.removed && { undoable: !!pairing.removed.sides }}
              refused={pairing.refused}
              onStart={startPairing}
              onRemove={(change) => void removePair(change)}
              onUndo={() => {
                const sides = pairing.removed?.sides;
                if (sides) void keepPair(sides);
              }}
              onOpen={(entry, line) => void handleOpenNoteLine(entry, line)}
            />
          )}

          <div className={`series-meetings${choosing ? ' is-pairing' : ''}`}>
            {data.meetings.map((entry) => {
              const grouped = SECTION_ORDER.map((sec) => ({
                ...sec,
                items: entry.items.filter((item) => item.section === sec.key),
              })).filter((sec) => sec.items.length > 0);

              return (
                <article
                  key={entry.meetingId}
                  className="history-section series-meeting-card"
                  aria-labelledby={`${id}-meeting-${entry.meetingId}`}
                >
                  <div className="series-meeting-head">
                    <div className="series-meeting-title-wrap">
                      <h2 id={`${id}-meeting-${entry.meetingId}`} tabIndex={-1}>
                        {entry.title}
                      </h2>
                      <p className="history-meta">
                        <span>{meetingDate(entry.startedAtMs)}</span>
                        {entry === last && (
                          <span className="history-tag">Last meeting</span>
                        )}
                        {entry.notesEdited && (
                          <span className="history-tag">Edited locally</span>
                        )}
                        {entry.archived && (
                          <span className="history-tag">Archived</span>
                        )}
                      </p>
                    </div>
                    <div className="series-meeting-actions">
                      <button
                        type="button"
                        className="secondary-button"
                        disabled={busy}
                        onClick={() => void handleOpenNoteLine(entry)}
                      >
                        <FileText size={15} aria-hidden="true" />
                        Open notes
                      </button>
                      <button
                        type="button"
                        className="secondary-button"
                        disabled={busy}
                        aria-label={`Unlink ${entry.title}`}
                        onClick={() => void handleUnlink(entry)}
                      >
                        <Unlink size={15} aria-hidden="true" />
                        Unlink
                      </button>
                    </div>
                  </div>

                  {grouped.map((group) => (
                    <div key={group.key} className="series-section-group">
                      <h3 className="series-section-heading">
                        {group.heading}
                      </h3>
                      {group.key === 'openQuestions' && call && (
                        <p className="series-pick-heading">{bring}</p>
                      )}
                      <ul className="series-item-list">
                        {group.items.map((item) => {
                          const itemKey = entryKey(item);
                          const isOpenQuestion =
                            item.section === 'openQuestions';
                          const selected = chosenQuestions.has(
                            questionPlace(
                              entry.meetingId,
                              item.citation.lineNumber,
                            ),
                          );
                          const chosen =
                            !!first && sameEntry(first.citation, item.citation);
                          const choice = !choosing
                            ? null
                            : !first
                              ? 'Choose'
                              : chosen
                                ? 'Chosen'
                                : first.citation.meetingId === entry.meetingId
                                  ? null
                                  : 'Pair with this';
                          return (
                            <li
                              key={itemKey}
                              className={`series-item-row${chosen ? ' is-chosen' : ''}`}
                            >
                              <div className="series-item-main">
                                {isOpenQuestion && call && (
                                  <label className="series-item-pick">
                                    <input
                                      type="checkbox"
                                      checked={selected}
                                      data-pick={`${entry.meetingId}:${item.citation.lineNumber}`}
                                      // Not `disabled`: the box keeps focus
                                      // while its write is out.
                                      aria-disabled={busy}
                                      aria-label={`${bring}: ${item.text}`}
                                      onChange={() =>
                                        void tick(
                                          {
                                            kind: 'question',
                                            seriesId,
                                            meetingId: entry.meetingId,
                                            meetingRevision: entry.revision,
                                            lineNumber:
                                              item.citation.lineNumber,
                                          },
                                          !selected,
                                          `${entry.meetingId}:${item.citation.lineNumber}`,
                                        )
                                      }
                                    />
                                    <span className="visually-hidden">
                                      {bring}
                                    </span>
                                  </label>
                                )}
                                <span className="series-item-text">
                                  {item.text}
                                </span>
                              </div>
                              <div className="series-item-controls">
                                <button
                                  type="button"
                                  className="series-note-cite"
                                  disabled={busy}
                                  aria-label={`Open saved note line ${item.citation.lineNumber} in ${entry.title}`}
                                  onClick={() =>
                                    void handleOpenNoteLine(
                                      entry,
                                      item.citation.lineNumber,
                                    )
                                  }
                                >
                                  Saved note · line {item.citation.lineNumber}
                                </button>
                                {choice && (
                                  <button
                                    type="button"
                                    className="secondary-button series-item-choose"
                                    aria-disabled={busy}
                                    aria-label={`${choice}: ${item.text}${
                                      chosen ? ' Press again to clear.' : ''
                                    }`}
                                    onClick={() => chooseEntry(item)}
                                  >
                                    {choice}
                                  </button>
                                )}
                              </div>
                            </li>
                          );
                        })}
                      </ul>
                    </div>
                  ))}

                  {entry === last && marksCurrent && saved.marks.length > 0 && (
                    <div className="series-section-group saved-marks">
                      <h3 className="series-section-heading">
                        Marks ({saved.marks.length})
                      </h3>
                      <ul>
                        {saved.marks.map(({ line, index }) => {
                          const speaker = lineSpeaker(
                            line,
                            saved.meeting!.speakerNames,
                            saved.meeting!.speakerMerges,
                          );
                          return (
                            <li key={index}>
                              <button
                                type="button"
                                className="saved-mark-line"
                                onClick={() =>
                                  void handleOpenNoteLine(
                                    entry,
                                    undefined,
                                    index,
                                  )
                                }
                              >
                                <time>{clockTime(line.atMs)}</time>
                                <span>
                                  {speaker && <strong>{speaker}</strong>}{' '}
                                  {line.text}
                                </span>
                              </button>
                            </li>
                          );
                        })}
                      </ul>
                    </div>
                  )}

                  {entry.openNotesFallback && (
                    <div className="series-fallback">
                      <p className="history-help">
                        {entry.missingReason ??
                          'Some formatting in these kept notes could not be extracted cleanly. Open notes to review it.'}
                      </p>
                      <button
                        type="button"
                        className="secondary-button"
                        disabled={busy}
                        onClick={() => void handleOpenNoteLine(entry)}
                      >
                        Open notes
                      </button>
                    </div>
                  )}
                </article>
              );
            })}
          </div>
        </>
      )}
    </div>
  );
}
