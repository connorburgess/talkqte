import { useEffect, useId, useRef } from 'react';
import { X } from 'lucide-react';
import { primaryNoteSource } from '../lib/commitments';
import { meetingDate, type CommitmentRecord } from '../lib/meetingHistory';
import type { SessionCommitment } from '../lib/sessionCommitments';
import type { SessionLooseEndItem } from '../lib/sessionLooseEnds';
import './meeting-commitments.css';
import './session-loose-ends.css';

function CommitmentRow({
  item: { key, record, checked },
  onToggle,
  onRemove,
  onOpenSource,
}: {
  item: SessionCommitment;
  onToggle: () => void;
  onRemove: () => void;
  onOpenSource: (lineNumber: number) => void;
}) {
  const { owner, due, text } = record.correction;
  const wording = text ?? record.quotedText;
  const line = primaryNoteSource(record.sources)?.lineNumber;
  return (
    <li className={`loose-ends-item${checked ? ' is-covered' : ''}`}>
      <div className="loose-ends-commitment">
        <label className="loose-ends-check">
          <input type="checkbox" checked={checked} onChange={onToggle} />
          <span className="loose-ends-text-wrap">
            <span className="loose-ends-text">{wording}</span>
            {(owner || due) && (
              <span className="commitment-badges">
                {owner && (
                  <span className="commitment-meta-chip">
                    <span className="commitment-meta-label">Owner</span>{' '}
                    <span>{owner}</span>
                  </span>
                )}
                {due && (
                  <span className="commitment-meta-chip">
                    <span className="commitment-meta-label">Due</span>{' '}
                    <span>{due}</span>
                  </span>
                )}
              </span>
            )}
          </span>
        </label>
        <div className="loose-ends-origin">
          {text && (
            <p className="loose-ends-quote">
              <span className="commitment-quote-label">Quoted from notes</span>{' '}
              {record.quotedText}
            </p>
          )}
          <div className="loose-ends-origin-row">
            <span className="loose-ends-source">
              {record.meetingTitle} · {meetingDate(record.meetingStartedAtMs)}
            </span>
            {line !== undefined && (
              <button
                type="button"
                className="commitment-cite-btn"
                data-loose-end-source={key}
                aria-label={`Saved note · line ${line}, ${record.meetingTitle}`}
                onClick={() => onOpenSource(line)}
              >
                Saved note · line {line}
              </button>
            )}
          </div>
        </div>
      </div>
      <button
        type="button"
        className="icon-button loose-ends-remove"
        aria-label={`Remove loose end: ${wording}`}
        title="Remove"
        onClick={onRemove}
      >
        <X size={14} aria-hidden="true" />
      </button>
    </li>
  );
}

export function SessionLooseEndsChecklist({
  items,
  commitments,
  checking,
  focusTarget,
  onFocusSettled,
  onToggleCommitment,
  onRemoveCommitment,
  onOpenCommitmentSource,
  targetLabel,
  invalidationNotice,
  onToggleChecked,
  onRemoveItem,
  onClearAll,
  onDismissNotice,
}: {
  items: SessionLooseEndItem[];
  commitments: SessionCommitment[];
  /** The commitments' sources are being read again; they stay hidden. */
  checking: boolean;
  /** Where focus lands once the list is ready: one commitment's source, by
   * key, or the heading. */
  focusTarget: { key?: string } | null;
  onFocusSettled: (found: boolean) => void;
  onToggleCommitment: (key: string) => void;
  onRemoveCommitment: (key: string) => void;
  onOpenCommitmentSource: (
    key: string,
    record: CommitmentRecord,
    lineNumber: number,
  ) => void;
  targetLabel: string;
  invalidationNotice: string;
  onToggleChecked: (key: string) => void;
  onRemoveItem: (key: string) => void;
  onClearAll: () => void;
  onDismissNotice: () => void;
}) {
  const id = useId();
  const panel = useRef<HTMLElement>(null);
  useEffect(() => {
    if (!focusTarget || checking) return;
    const source =
      focusTarget.key &&
      panel.current?.querySelector<HTMLElement>(
        `[data-loose-end-source="${focusTarget.key}"]`,
      );
    // The reading position is already back where it was; focus keeps it.
    if (source) source.focus({ preventScroll: true });
    else panel.current?.querySelector('h2')?.focus();
    onFocusSettled(!!panel.current);
  }, [focusTarget, checking, onFocusSettled]);

  const total = items.length + commitments.length;
  if (total === 0 && !invalidationNotice) return null;

  const coveredCount = [...items, ...commitments].filter(
    (item) => item.checked,
  ).length;
  const covered = `${coveredCount}/${total} covered`;

  return (
    <section
      ref={panel}
      className="loose-ends-panel"
      aria-labelledby={`${id}-heading`}
    >
      <div className="loose-ends-head">
        <div>
          <p className="loose-ends-kicker">Private · {targetLabel}</p>
          <h2 id={`${id}-heading`} tabIndex={-1}>
            Loose ends
          </h2>
        </div>
        {total > 0 && (
          <div className="loose-ends-head-actions">
            {/* As wide either way, so the header wraps the same. */}
            <span
              className="loose-ends-count"
              style={{ minWidth: `${covered.length}ch` }}
            >
              {checking ? 'Checking…' : covered}
            </span>
            <button
              type="button"
              className="text-button loose-ends-clear"
              onClick={onClearAll}
            >
              Clear
            </button>
          </div>
        )}
      </div>

      {invalidationNotice && (
        <div className="loose-ends-alert" role="alert">
          <p>{invalidationNotice}</p>
          <button
            type="button"
            className="text-button"
            onClick={onDismissNotice}
          >
            Dismiss
          </button>
        </div>
      )}

      {total > 0 && (
        <>
          <p className="loose-ends-help">
            Only you can tick these off. A tick means covered this time. It
            never closes a commitment or edits the earlier meeting. Cleared when
            you stop.
          </p>
          <ul className="loose-ends-list">
            {items.map((item) => (
              <li
                key={item.key}
                className={`loose-ends-item${item.checked ? ' is-covered' : ''}`}
              >
                <label className="loose-ends-check">
                  <input
                    type="checkbox"
                    checked={item.checked}
                    onChange={() => onToggleChecked(item.key)}
                  />
                  <span className="loose-ends-text-wrap">
                    <span className="loose-ends-text">{item.text}</span>
                    <span className="loose-ends-source">
                      {item.meetingTitle} · Saved note · line{' '}
                      {item.citation.lineNumber}
                    </span>
                  </span>
                </label>
                <button
                  type="button"
                  className="icon-button loose-ends-remove"
                  aria-label={`Remove loose end: ${item.text}`}
                  title="Remove"
                  onClick={() => onRemoveItem(item.key)}
                >
                  <X size={14} aria-hidden="true" />
                </button>
              </li>
            ))}
            {commitments.length > 0 && (
              <li className="loose-ends-group">
                {/* Hidden, not removed, so nothing beside the list moves. */}
                <ul
                  className={`loose-ends-list${checking ? ' is-checking' : ''}`}
                  aria-label="Commitments"
                >
                  {commitments.map((item) => (
                    <CommitmentRow
                      key={item.key}
                      item={item}
                      onToggle={() => onToggleCommitment(item.key)}
                      onRemove={() => onRemoveCommitment(item.key)}
                      onOpenSource={(line) =>
                        onOpenCommitmentSource(item.key, item.record, line)
                      }
                    />
                  ))}
                </ul>
              </li>
            )}
          </ul>
        </>
      )}
    </section>
  );
}
