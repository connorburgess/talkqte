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
  type SeriesChange,
  type SeriesLooseEnds,
  type SeriesMeetingEntry,
} from '../lib/meetingHistory';
import {
  looseEndItemKey,
  type SessionLooseEndInput,
} from '../lib/sessionLooseEnds';
import { useBodyEscape } from '../lib/useBodyEscape';
import { PairingBar, SeriesPairs } from './SeriesPairs';
import './meeting-series.css';

const SECTION_ORDER: { key: LooseEndSection; heading: string }[] = [
  { key: 'decisions', heading: 'Decisions' },
  { key: 'openQuestions', heading: 'Open at this meeting' },
  { key: 'actionItems', heading: 'Action items' },
];

export interface NoteJumpTarget {
  meetingId: string;
  revision: number;
  lineNumber?: number;
}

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

export function MeetingSeriesView({
  seriesId,
  refreshKey,
  onBack,
  onOpenMeetingNotes,
  onSeriesDissolved,
  onSeriesInvalidated,
  checklistKeys,
  onToggleChecklistItem,
  checklistTargetLabel,
  checklistCount,
  onGoToNotebook,
}: {
  seriesId: string;
  refreshKey?: number;
  onBack: () => void;
  onOpenMeetingNotes: (target: NoteJumpTarget) => void;
  onSeriesDissolved: (seriesId: string, notice: string) => void;
  onSeriesInvalidated: (seriesId: string, message: string) => void;
  checklistKeys: Set<string>;
  onToggleChecklistItem: (input: SessionLooseEndInput) => void;
  checklistTargetLabel: string;
  checklistCount: number;
  onGoToNotebook: () => void;
}) {
  const id = useId();
  const [data, setData] = useState<SeriesLooseEnds | null>(null);
  const [loading, setLoading] = useState(true);
  const [busy, setBusy] = useState(false);
  const [error, setError] = useState('');
  const [invalidatedMessage, setInvalidatedMessage] = useState('');
  const [notice, setNotice] = useState('');
  const [pairing, setPairing] = useState(NOT_PAIRING);
  const [pairStatus, setPairStatus] = useState('');
  const page = useRef<HTMLDivElement>(null);
  /** Where focus goes once a render shows it, whichever read brings it. */
  const focusNext = useRef<string | null>(null);
  /** The last press, where it was (no place for a key) and what it did. */
  const press = useRef<{ at: [number, number] | null; paired: boolean }>({
    at: null,
    paired: false,
  });
  const settledAt = useRef(0);
  const readGenRef = useRef(0);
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

  /** Drops the second click of a double click, whatever is under it now. A
   * press elsewhere is meant, so it always counts. */
  const dropSecondPress = (event: MouseEvent) => {
    const { at } = press.current;
    // A key press reports no click count.
    const here: [number, number] | null = event.detail
      ? [event.clientX, event.clientY]
      : null;
    const same =
      at && here
        ? Math.hypot(at[0] - here[0], at[1] - here[1]) <= SAME_SPOT_PX
        : at === here;
    if (same && performance.now() < settledAt.current) {
      event.preventDefault();
      event.stopPropagation();
    } else if (!busy) {
      press.current = { at: here, paired: false };
      settledAt.current = 0;
    }
  };

  const accept = useCallback((fresh: SeriesLooseEnds) => {
    setData(fresh);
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
      setLoading(true);
      setError('');
      setInvalidatedMessage('');
      try {
        const result = await readMeetingSeriesLooseEnds(seriesId);
        if (gen !== readGenRef.current) return;
        accept(result);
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
    try {
      const fresh = await readMeetingSeriesLooseEnds(seriesId);
      if (gen === readGenRef.current) accept(fresh);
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
    void (async () => {
      try {
        await verifyMeetingSeriesSources(current.provenance);
        if (gen !== readGenRef.current) return;
        const fresh = await readMeetingSeriesLooseEnds(seriesId);
        if (gen !== readGenRef.current) return;
        accept(fresh);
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
    entry: SeriesMeetingEntry,
    lineNumber?: number,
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
      });
    } finally {
      setBusy(false);
    }
  };

  const handleToggleQuestion = async (
    entry: SeriesMeetingEntry,
    item: LooseEndItem,
  ) => {
    const current = dataRef.current;
    if (!current || busy) return;
    const ok = await verifyBeforeAction();
    if (!ok) return;
    onToggleChecklistItem({
      seriesId: current.series.id,
      seriesName: current.series.name,
      meetingTitle: entry.title,
      meetingStartedAtMs: entry.startedAtMs,
      text: item.text,
      citation: item.citation,
      provenance: current.provenance,
    });
  };

  const startPairing = () => {
    if (busy) return;
    press.current.paired = true;
    focusNext.current = '.series-pairing-prompt';
    setPairStatus('');
    setPairing((now) => ({ ...now, choosing: {}, refused: '' }));
  };

  /** Escape is not a click, so what is pressed after it counts at once. */
  const cancelPairing = (clicked = false) => {
    if (busy || !pairing.choosing) return false;
    press.current.paired = clicked;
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
    setPairing(NOT_PAIRING);
    setPairStatus('');
    const pairs = dataRef.current?.changes ?? [];
    const lost = pairs.filter(({ sides }) =>
      sides.some(({ meetingId }) => meetingId === entry.meetingId),
    ).length;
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
          } The meeting was not changed.`,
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
        } The meeting was not changed.`,
      );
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

  return (
    <div
      ref={page}
      className="history series-view"
      onClickCapture={dropSecondPress}
      onKeyDown={(event) => {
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
        {checklistCount > 0 && !invalidatedMessage && (
          <button
            type="button"
            className="secondary-button"
            onClick={onGoToNotebook}
          >
            Open Loose ends in notebook ({checklistCount})
          </button>
        )}
      </div>

      <p className={notice ? 'history-help' : 'visually-hidden'} role="status">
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
            <p className="history-help">
              Grouped by meeting, newest first. Entries are read directly from
              each meeting’s saved notes with no automatic pairing. Pick open
              questions to carry into your private checklist for{' '}
              {checklistTargetLabel}.
            </p>
          </header>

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
                      <h2 id={`${id}-meeting-${entry.meetingId}`}>
                        {entry.title}
                      </h2>
                      <p className="history-meta">
                        <span>{meetingDate(entry.startedAtMs)}</span>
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
                      <ul className="series-item-list">
                        {group.items.map((item) => {
                          const itemKey = looseEndItemKey(item.citation);
                          const isOpenQuestion =
                            item.section === 'openQuestions';
                          const selected = checklistKeys.has(itemKey);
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
                                {isOpenQuestion && (
                                  <label className="series-item-pick">
                                    <input
                                      type="checkbox"
                                      checked={selected}
                                      disabled={busy}
                                      aria-label={`Carry to session checklist: ${item.text}`}
                                      onChange={() =>
                                        void handleToggleQuestion(entry, item)
                                      }
                                    />
                                    <span className="visually-hidden">
                                      Carry to session checklist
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
