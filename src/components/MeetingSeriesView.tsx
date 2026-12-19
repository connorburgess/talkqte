import { useCallback, useEffect, useId, useRef, useState } from 'react';
import { ArrowLeft, FileText, Unlink } from 'lucide-react';
import {
  failure,
  meetingDate,
  readMeetingSeriesLooseEnds,
  SOURCE_UNVERIFIED_AFTER_DELETION_MESSAGE,
  unlinkMeetingFromSeries,
  verifyMeetingSeriesSources,
  type LooseEndItem,
  type LooseEndSection,
  type SeriesLooseEnds,
  type SeriesMeetingEntry,
} from '../lib/meetingHistory';
import {
  looseEndItemKey,
  type SessionLooseEndInput,
} from '../lib/sessionLooseEnds';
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
  const readGenRef = useRef(0);
  const dataRef = useRef<SeriesLooseEnds | null>(null);
  dataRef.current = data;
  const onSeriesInvalidatedRef = useRef(onSeriesInvalidated);
  onSeriesInvalidatedRef.current = onSeriesInvalidated;
  const backButton = useRef<HTMLButtonElement>(null);
  const errorBox = useRef<HTMLParagraphElement>(null);
  const firstMountRef = useRef(true);

  const loadSeries = useCallback(
    async (focusBack: boolean) => {
      const gen = ++readGenRef.current;
      setLoading(true);
      setError('');
      setInvalidatedMessage('');
      try {
        const result = await readMeetingSeriesLooseEnds(seriesId);
        if (gen !== readGenRef.current) return;
        setData(result);
        if (focusBack) {
          requestAnimationFrame(() => backButton.current?.focus());
        }
      } catch (problem) {
        if (gen !== readGenRef.current) return;
        const message = failure(problem, 'That series could not be opened.');
        setData(null);
        if (message === SOURCE_UNVERIFIED_AFTER_DELETION_MESSAGE) {
          setInvalidatedMessage(message);
          onSeriesInvalidatedRef.current(seriesId, message);
        } else {
          setError(message);
        }
        requestAnimationFrame(() => errorBox.current?.focus());
      } finally {
        if (gen === readGenRef.current) setLoading(false);
      }
    },
    [seriesId],
  );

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
        setData(fresh);
      } catch (problem) {
        if (gen !== readGenRef.current) return;
        const message = failure(
          problem,
          SOURCE_UNVERIFIED_AFTER_DELETION_MESSAGE,
        );
        setData(null);
        setNotice('');
        if (message === SOURCE_UNVERIFIED_AFTER_DELETION_MESSAGE) {
          setInvalidatedMessage(message);
          onSeriesInvalidatedRef.current(seriesId, message);
        } else {
          setError(message);
        }
        requestAnimationFrame(() => errorBox.current?.focus());
      }
    })();
  }, [refreshKey, seriesId]);

  const verifyBeforeAction = async (): Promise<boolean> => {
    const current = dataRef.current;
    if (!current) return false;
    try {
      await verifyMeetingSeriesSources(current.provenance);
      return true;
    } catch (problem) {
      const message = failure(
        problem,
        SOURCE_UNVERIFIED_AFTER_DELETION_MESSAGE,
      );
      setData(null);
      setNotice('');
      if (message === SOURCE_UNVERIFIED_AFTER_DELETION_MESSAGE) {
        setInvalidatedMessage(message);
        onSeriesInvalidated(seriesId, message);
      } else {
        setError(message);
      }
      requestAnimationFrame(() => errorBox.current?.focus());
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

  const handleUnlink = async (entry: SeriesMeetingEntry) => {
    if (busy) return;
    setBusy(true);
    setError('');
    setNotice('');
    try {
      const surviving = await unlinkMeetingFromSeries(
        seriesId,
        entry.meetingId,
      );
      if (surviving === null) {
        onSeriesDissolved(
          seriesId,
          'Series dissolved after unlinking. The meeting was not changed.',
        );
        return;
      }
      setNotice('Unlinked from series. The meeting was not changed.');
      await loadSeries(false);
    } catch (problem) {
      const message = failure(problem, 'That meeting could not be unlinked.');
      if (message === SOURCE_UNVERIFIED_AFTER_DELETION_MESSAGE) {
        setData(null);
        setInvalidatedMessage(message);
        onSeriesInvalidated(seriesId, message);
      } else {
        setError(message);
      }
      requestAnimationFrame(() => errorBox.current?.focus());
    } finally {
      setBusy(false);
    }
  };

  return (
    <div className="history series-view">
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

      <p className="visually-hidden" role="status">
        {notice}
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

          <div className="series-meetings">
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
                          return (
                            <li key={itemKey} className="series-item-row">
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
                                  className="text-button series-note-cite"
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
