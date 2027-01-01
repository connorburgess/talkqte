import {
  useEffect,
  useId,
  useLayoutEffect,
  useMemo,
  useRef,
  useState,
} from 'react';
import { Link2, X } from 'lucide-react';
import {
  addMeetingsToSeries,
  createMeetingSeries,
  failure,
  meetingDate,
  type KeptMeeting,
  type KeptSummary,
  type MeetingRef,
  type MeetingSeries,
} from '../lib/meetingHistory';
import { dropSecondPress } from '../lib/secondPress';
import { useBodyEscape } from '../lib/useBodyEscape';
import './meeting-series.css';

export function MeetingSeriesPicker({
  anchor,
  meetings,
  existingSeries,
  onRefresh,
  onSaved,
  onClose,
}: {
  anchor: KeptMeeting;
  meetings: KeptSummary[];
  existingSeries: MeetingSeries[];
  onRefresh: () => Promise<void>;
  onSaved: (series: MeetingSeries) => void;
  onClose: () => void;
}) {
  const id = useId();
  const dialog = useRef<HTMLDialogElement>(null);
  const nameInput = useRef<HTMLInputElement>(null);
  const seriesSelect = useRef<HTMLSelectElement>(null);
  const errorBox = useRef<HTMLParagraphElement>(null);

  // Series that do not already contain the anchor meeting can have it added.
  const joinableSeries = useMemo(
    () => existingSeries.filter((s) => !s.meetingIds.includes(anchor.id)),
    [existingSeries, anchor.id],
  );

  const [mode, setMode] = useState<'new' | 'existing'>('new');
  const [seriesName, setSeriesName] = useState('');
  const [targetSeriesId, setTargetSeriesId] = useState(
    () => joinableSeries[0]?.id ?? '',
  );
  // Distinct selected meeting IDs (excluding anchor, which is always included).
  // Never pre-select or suggest by title, people, folder, or date.
  const [pickedIds, setPickedIds] = useState<string[]>([]);
  const [busy, setBusy] = useState(false);
  const [error, setError] = useState('');

  useEffect(() => {
    if (
      mode === 'existing' &&
      !joinableSeries.some((s) => s.id === targetSeriesId)
    ) {
      setTargetSeriesId(joinableSeries[0]?.id ?? '');
    }
    if (mode === 'existing' && joinableSeries.length === 0) {
      setMode('new');
    }
  }, [joinableSeries, mode, targetSeriesId]);

  useLayoutEffect(() => {
    const node = dialog.current;
    if (!node) return;
    if (!node.open) node.showModal();
    requestAnimationFrame(() => nameInput.current?.focus());
    return () => {
      if (node.open) node.close();
    };
  }, []);

  const dismiss = () => {
    if (busy) return;
    dialog.current?.close();
    onClose();
  };

  useBodyEscape(true, () => {
    if (busy) return false;
    dismiss();
    return true;
  });

  const selectedExistingSeries =
    mode === 'existing'
      ? (joinableSeries.find((s) => s.id === targetSeriesId) ?? null)
      : null;

  const excludedIds = useMemo(() => {
    const set = new Set<string>([anchor.id]);
    if (selectedExistingSeries) {
      for (const memberId of selectedExistingSeries.meetingIds) {
        set.add(memberId);
      }
    }
    return set;
  }, [anchor.id, selectedExistingSeries]);

  const candidates = useMemo(
    () => meetings.filter((item) => !excludedIds.has(item.id)),
    [meetings, excludedIds],
  );

  // Drop picked IDs that are no longer valid candidates after a refresh or mode switch.
  const validPicked = useMemo(
    () =>
      pickedIds
        .map((pickedId) => candidates.find((c) => c.id === pickedId))
        .filter((item): item is KeptSummary => Boolean(item)),
    [pickedIds, candidates],
  );

  const toggleCandidate = (candidateId: string) => {
    setError('');
    setPickedIds((prev) =>
      prev.includes(candidateId)
        ? prev.filter((item) => item !== candidateId)
        : [...prev, candidateId],
    );
  };

  const canSave =
    !busy &&
    (mode === 'new'
      ? seriesName.trim().length > 0 && validPicked.length >= 1
      : Boolean(selectedExistingSeries));

  const submit = async () => {
    if (!canSave) return;
    setBusy(true);
    setError('');
    try {
      const members: MeetingRef[] = [
        { id: anchor.id, revision: anchor.revision },
        ...validPicked.map((item) => ({
          id: item.id,
          revision: item.revision,
        })),
      ];
      const saved =
        mode === 'new'
          ? await createMeetingSeries(seriesName.trim(), members)
          : await addMeetingsToSeries(selectedExistingSeries!.id, members);
      dialog.current?.close();
      onSaved(saved);
    } catch (problem) {
      setError(
        failure(
          problem,
          'Those links could not be saved. Review the refreshed list and try again.',
        ),
      );
      await onRefresh().catch(() => undefined);
      requestAnimationFrame(() => errorBox.current?.focus());
    } finally {
      setBusy(false);
    }
  };

  const anchorSummary = {
    id: anchor.id,
    title: anchor.title,
    startedAtMs: anchor.startedAtMs,
    archived: Boolean(anchor.archived),
  };

  const inspectionRecords = [anchorSummary, ...validPicked];

  return (
    <dialog
      ref={dialog}
      className="export-dialog series-picker-dialog"
      aria-labelledby={`${id}-title`}
      onKeyDown={(event) => {
        if (event.key === 'Escape') {
          event.stopPropagation();
        }
      }}
      onCancel={(event) => {
        event.preventDefault();
        dismiss();
      }}
    >
      <div className="dialog-heading">
        <div className="series-picker-heading">
          <Link2 size={16} aria-hidden="true" />
          <h2 id={`${id}-title`}>Link meetings</h2>
        </div>
        <button
          type="button"
          className="text-button"
          disabled={busy}
          onClick={(event) => {
            // The page is under the pointer now, with its own buttons.
            dropSecondPress(event.nativeEvent);
            dismiss();
          }}
          aria-label="Close Link meetings"
        >
          <X size={16} aria-hidden="true" />
          Close
        </button>
      </div>

      <form
        className="series-picker-body"
        onSubmit={(event) => {
          event.preventDefault();
          void submit();
        }}
      >
        <p className="history-help">
          Choose meetings manually to review them together in Since last time.
          TalkQTE never suggests links from titles, people, folders, or dates.
        </p>

        {joinableSeries.length > 0 && (
          <div
            className="series-picker-mode"
            role="radiogroup"
            aria-label="Link destination"
          >
            <label className="series-picker-radio">
              <input
                type="radio"
                name={`${id}-mode`}
                checked={mode === 'new'}
                disabled={busy}
                onChange={() => {
                  setMode('new');
                  setError('');
                  requestAnimationFrame(() => nameInput.current?.focus());
                }}
              />
              <span>New series</span>
            </label>
            <label className="series-picker-radio">
              <input
                type="radio"
                name={`${id}-mode`}
                checked={mode === 'existing'}
                disabled={busy}
                onChange={() => {
                  setMode('existing');
                  setError('');
                  requestAnimationFrame(() => seriesSelect.current?.focus());
                }}
              />
              <span>Add to existing series</span>
            </label>
          </div>
        )}

        {mode === 'new' ? (
          <label className="history-field" htmlFor={`${id}-name`}>
            Series name
            <input
              ref={nameInput}
              id={`${id}-name`}
              type="text"
              maxLength={120}
              value={seriesName}
              placeholder="e.g. Weekly design review"
              disabled={busy}
              onChange={(event) => {
                setSeriesName(event.target.value);
                if (error) setError('');
              }}
            />
          </label>
        ) : (
          <label className="history-field" htmlFor={`${id}-existing`}>
            Existing series
            <select
              ref={seriesSelect}
              id={`${id}-existing`}
              className="history-folder-select"
              value={targetSeriesId}
              disabled={busy}
              onChange={(event) => {
                setTargetSeriesId(event.target.value);
                setError('');
              }}
            >
              {joinableSeries.map((series) => (
                <option key={series.id} value={series.id}>
                  {series.name} ({series.meetingIds.length} meetings)
                </option>
              ))}
            </select>
          </label>
        )}

        <fieldset className="series-picker-candidates">
          <legend>
            {mode === 'new'
              ? 'Select at least one other meeting to link'
              : 'Optional: also add other meetings'}
          </legend>
          {candidates.length === 0 ? (
            <p className="history-help">
              No other saved meetings are available to link.
            </p>
          ) : (
            <ul className="series-picker-list">
              {candidates.map((item) => {
                const checked = pickedIds.includes(item.id);
                return (
                  <li key={item.id} className="series-picker-option">
                    <label className="series-picker-option-label">
                      <input
                        type="checkbox"
                        checked={checked}
                        disabled={busy}
                        onChange={() => toggleCandidate(item.id)}
                      />
                      <span className="series-picker-option-text">
                        <span className="series-picker-option-title">
                          {item.title}
                        </span>
                        <span className="series-picker-option-meta">
                          <span>{meetingDate(item.startedAtMs)}</span>
                          {item.archived && (
                            <span className="history-tag">Archived</span>
                          )}
                        </span>
                      </span>
                    </label>
                  </li>
                );
              })}
            </ul>
          )}
        </fieldset>

        <section
          className="series-picker-inspect"
          aria-labelledby={`${id}-inspect-title`}
        >
          <h3 id={`${id}-inspect-title`}>
            {mode === 'new'
              ? `Meetings in this series (${inspectionRecords.length})`
              : `Meetings to add (${inspectionRecords.length})`}
          </h3>
          <ul className="series-picker-inspect-list">
            {inspectionRecords.map((item) => (
              <li key={item.id}>
                <span className="series-picker-inspect-name">{item.title}</span>
                <span className="series-picker-inspect-date">
                  {meetingDate(item.startedAtMs)}
                  {item.archived ? ' · Archived' : ''}
                </span>
              </li>
            ))}
          </ul>
        </section>

        {error && (
          <p
            ref={errorBox}
            tabIndex={-1}
            role="alert"
            className="series-picker-error"
          >
            {error}
          </p>
        )}

        <div className="series-picker-actions">
          <button type="submit" className="primary-button" disabled={!canSave}>
            {busy ? 'Saving…' : 'Save links'}
          </button>
          <button
            type="button"
            className="secondary-button"
            disabled={busy}
            onClick={(event) => {
              dropSecondPress(event.nativeEvent);
              dismiss();
            }}
          >
            Cancel
          </button>
        </div>
      </form>
    </dialog>
  );
}
