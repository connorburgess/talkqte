import { useEffect, useId, useRef } from 'react';
import { X } from 'lucide-react';
import { primaryNoteSource, transcriptSources } from '../lib/commitments';
import {
  fromMarkedLine,
  meetingDate,
  type CommitmentRecord,
} from '../lib/meetingHistory';
import { clockTime } from '../lib/types';
import type { SessionCommitment } from '../lib/sessionCommitments';
import type { SessionLooseEndItem } from '../lib/sessionLooseEnds';
import './meeting-commitments.css';
import './session-loose-ends.css';

function CommitmentRow({
  item: { key, record, checked },
  unread,
  onToggle,
  onRemove,
  onOpenSource,
}: {
  item: SessionCommitment;
  /** Saved history changed and this row has not been read again yet. */
  unread: boolean;
  onToggle: () => void;
  onRemove: () => void;
  onOpenSource: (source: CommitmentSource) => void;
}) {
  const { owner, due, text } = record.correction;
  const marked = fromMarkedLine(record);
  // A marked line's words are read from its line every time. Until that read
  // has answered they are neither shown nor named.
  const held = marked && unread;
  const wording = text ?? record.quotedText;
  const named = held && !text ? 'a commitment' : wording;
  const line = primaryNoteSource(record.sources)?.lineNumber;
  const [said] = marked ? transcriptSources(record.sources) : [];
  return (
    <li
      className={`loose-ends-item${checked ? ' is-covered' : ''}${held ? ' is-unread' : ''}`}
    >
      <div className="loose-ends-commitment">
        <label className="loose-ends-check">
          <input type="checkbox" checked={checked} onChange={onToggle} />
          <span className="loose-ends-text-wrap">
            <span className={`loose-ends-text${text ? ' is-typed' : ''}`}>
              {wording}
            </span>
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
              <span className="commitment-quote-label">
                {marked ? 'Marked line' : 'Quoted from notes'}
              </span>{' '}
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
                onClick={() => onOpenSource({ lineNumber: line })}
              >
                Saved note · line {line}
              </button>
            )}
            {said && (
              <button
                type="button"
                className="commitment-cite-btn"
                data-loose-end-source={key}
                aria-label={`Transcript ${clockTime(said.atMs)}, ${record.meetingTitle}`}
                onClick={() =>
                  onOpenSource({ transcriptLineIndex: said.lineIndex })
                }
              >
                Transcript {clockTime(said.atMs)}
              </button>
            )}
          </div>
        </div>
      </div>
      <button
        type="button"
        className="icon-button loose-ends-remove"
        aria-label={`Remove loose end: ${named}`}
        title="Remove"
        onClick={onRemove}
      >
        <X size={14} aria-hidden="true" />
      </button>
    </li>
  );
}

/** Where a commitment on the checklist came from: a line of the saved notes,
 * or the marked line of the transcript. */
export type CommitmentSource =
  { lineNumber: number } | { transcriptLineIndex: number };

export function SessionLooseEndsChecklist({
  items,
  commitments,
  checking,
  unread,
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
  /** Sources are being read again; every row stays hidden. */
  checking: boolean;
  /** Saved history changed and the commitments were not read again yet. */
  unread: boolean;
  /** Where focus lands once the list is ready: one commitment's source, by
   * key, or the heading. */
  focusTarget: { key?: string } | null;
  onFocusSettled: (found: boolean) => void;
  onToggleCommitment: (key: string) => void;
  onRemoveCommitment: (key: string) => void;
  onOpenCommitmentSource: (
    key: string,
    record: CommitmentRecord,
    source: CommitmentSource,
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
          {/* Hidden, not removed, so nothing beside the list moves. */}
          <ul className={`loose-ends-list${checking ? ' is-checking' : ''}`}>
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
                <ul className="loose-ends-list" aria-label="Commitments">
                  {commitments.map((item) => (
                    <CommitmentRow
                      key={item.key}
                      item={item}
                      unread={unread}
                      onToggle={() => onToggleCommitment(item.key)}
                      onRemove={() => onRemoveCommitment(item.key)}
                      onOpenSource={(source) =>
                        onOpenCommitmentSource(item.key, item.record, source)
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
