import { useId } from 'react';
import {
  meetingDate,
  type LooseEndItem,
  type LooseEndSection,
  type SeriesChange,
  type SeriesChangeSide,
  type SeriesMeetingEntry,
} from '../lib/meetingHistory';
import './series-pairs.css';

const KIND: Record<LooseEndSection, string> = {
  decisions: 'Decision',
  openQuestions: 'Open question',
  actionItems: 'Action item',
};

/** Says which entry to choose next, and stays in view over the meetings. */
export function PairingBar({
  first,
  firstMeeting,
  busy,
  onCancel,
}: {
  first?: LooseEndItem;
  firstMeeting?: string;
  busy: boolean;
  onCancel: () => void;
}) {
  return (
    <div className="series-pairing-bar">
      <div className="series-pairing-words">
        <p tabIndex={-1} className="series-pairing-prompt">
          {first
            ? 'Now choose an entry from another meeting.'
            : 'Choose an entry from one meeting.'}
        </p>
        {first && (
          <p className="series-pairing-first">
            First: “{first.text}” · {firstMeeting}
          </p>
        )}
      </div>
      <button
        type="button"
        className="secondary-button"
        aria-disabled={busy}
        onClick={onCancel}
      >
        Cancel
      </button>
    </div>
  );
}

function words(side: SeriesChangeSide) {
  return side.item ? `“${side.item.text}”` : 'an entry that is no longer there';
}

/** Entries the person paired, side by side. It shows both and compares
 * nothing: no wording, order or mark here may say that something changed. */
export function SeriesPairs({
  changes,
  meetings,
  canPair,
  busy,
  removed,
  refused,
  onStart,
  onRemove,
  onUndo,
  onOpen,
}: {
  changes: SeriesChange[];
  meetings: SeriesMeetingEntry[];
  canPair: boolean;
  busy: boolean;
  removed: { undoable: boolean } | null;
  refused: string;
  onStart: () => void;
  onRemove: (change: SeriesChange) => void;
  onUndo: () => void;
  onOpen: (entry: SeriesMeetingEntry, lineNumber?: number) => void;
}) {
  const id = useId();
  const start = canPair && (
    <button
      type="button"
      className="secondary-button series-pair-start"
      aria-disabled={busy}
      onClick={onStart}
    >
      Pair two entries
    </button>
  );
  const alert = refused && (
    <p
      role="alert"
      className="series-picker-error series-pair-refused"
      tabIndex={-1}
    >
      {refused}
    </p>
  );
  if (!changes.length && !removed) {
    return (
      <>
        {alert}
        {start && <div>{start}</div>}
      </>
    );
  }

  const side = (which: 'Earlier' | 'Later', side: SeriesChangeSide) => {
    const entry = meetings.find(
      ({ meetingId }) => meetingId === side.meetingId,
    );
    if (!entry) return null;
    const line = side.item?.citation.lineNumber;
    return (
      <div className="series-pair-side">
        <p className="series-section-heading">
          {which} · {KIND[side.section]}
        </p>
        {side.item ? (
          <p className="series-pair-words">{side.item.text}</p>
        ) : (
          <p className="history-help">
            This line is no longer in the saved notes as you paired it, so
            nothing is shown.
          </p>
        )}
        <p className="history-meta">
          <span>{entry.title}</span>
          <span>{meetingDate(entry.startedAtMs)}</span>
        </p>
        {line ? (
          <button
            type="button"
            className="series-note-cite"
            aria-disabled={busy}
            aria-label={`Saved note · line ${line} in ${entry.title}, ${which.toLowerCase()} entry of this pair`}
            onClick={() => onOpen(entry, line)}
          >
            Saved note · line {line}
          </button>
        ) : (
          <button
            type="button"
            className="secondary-button"
            aria-disabled={busy}
            aria-label={`Open notes of ${entry.title}`}
            onClick={() => onOpen(entry)}
          >
            Open notes
          </button>
        )}
      </div>
    );
  };

  return (
    <section
      className="history-section series-pairs"
      aria-labelledby={`${id}-heading`}
    >
      <div className="series-pairs-head">
        <h2 id={`${id}-heading`}>Entries you paired ({changes.length})</h2>
        {start}
      </div>
      {alert}
      {removed && (
        <p role="status" className="series-pair-removed" tabIndex={-1}>
          <span id={`${id}-removed`}>Pair removed.</span>
          {removed.undoable && (
            <>
              {' '}
              <button
                type="button"
                className="text-button series-pair-undo"
                aria-describedby={`${id}-removed`}
                aria-disabled={busy}
                onClick={onUndo}
              >
                Undo
              </button>
            </>
          )}
        </p>
      )}
      {changes.length > 0 && (
        <>
          <p className="history-help">
            You chose these. TalkQTE hasn’t checked whether anything changed.
          </p>
          <ul className="series-pair-list">
            {changes.map((change) => {
              const [earlier, later] = change.sides;
              const both = `${words(earlier)} and ${words(later)}`;
              return (
                <li key={change.id}>
                  <div
                    role="group"
                    aria-label={`Pair: ${both}`}
                    className="series-pair"
                    data-pair={change.id}
                    tabIndex={-1}
                  >
                    <div className="series-pair-sides">
                      {side('Earlier', earlier)}
                      {side('Later', later)}
                    </div>
                    <button
                      type="button"
                      className="text-button series-pair-remove"
                      aria-label={`Remove pair: ${both}`}
                      aria-disabled={busy}
                      onClick={() => onRemove(change)}
                    >
                      Remove pair
                    </button>
                  </div>
                </li>
              );
            })}
          </ul>
        </>
      )}
    </section>
  );
}
