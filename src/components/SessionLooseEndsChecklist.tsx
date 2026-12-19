import { useId } from 'react';
import { X } from 'lucide-react';
import type { SessionLooseEndItem } from '../lib/sessionLooseEnds';
import './session-loose-ends.css';

export function SessionLooseEndsChecklist({
  items,
  targetLabel,
  invalidationNotice,
  onToggleChecked,
  onRemoveItem,
  onClearAll,
  onDismissNotice,
}: {
  items: SessionLooseEndItem[];
  targetLabel: string;
  invalidationNotice: string;
  onToggleChecked: (key: string) => void;
  onRemoveItem: (key: string) => void;
  onClearAll: () => void;
  onDismissNotice: () => void;
}) {
  const id = useId();
  if (items.length === 0 && !invalidationNotice) return null;

  const coveredCount = items.filter((item) => item.checked).length;

  return (
    <section className="loose-ends-panel" aria-labelledby={`${id}-heading`}>
      <div className="loose-ends-head">
        <div>
          <p className="loose-ends-kicker">Private · {targetLabel}</p>
          <h2 id={`${id}-heading`}>Loose ends</h2>
        </div>
        {items.length > 0 && (
          <div className="loose-ends-head-actions">
            <span className="loose-ends-count">
              {coveredCount}/{items.length} covered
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

      {items.length > 0 && (
        <>
          <p className="loose-ends-help">
            Only you can tick these off. Checking means covered this time and
            never edits the earlier meeting. Cleared when you stop.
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
          </ul>
        </>
      )}
    </section>
  );
}
