import {
  useEffect,
  useId,
  useLayoutEffect,
  useRef,
  type MouseEvent,
} from 'react';
import { X } from 'lucide-react';
import { primaryNoteSource, transcriptSources } from '../lib/commitments';
import {
  fromMarkedLine,
  meetingDate,
  type CommitmentRecord,
} from '../lib/meetingHistory';
import { dropHeldPresses, dropSecondPress, settle } from '../lib/secondPress';
import { clockTime } from '../lib/types';
import type { ChecklistCommitment, ChecklistQuestion } from '../lib/nextCall';
import './meeting-commitments.css';
import './session-loose-ends.css';

/** As long as lib/secondPress.ts ignores a second click in the same place. */
const SETTLE_MS = 500;

function CommitmentRow({
  item: { key, record, checked },
  unread,
  onToggle,
  onRemove,
  onOpenSource,
}: {
  item: ChecklistCommitment;
  /** Saved history changed and this row has not been read again yet. */
  unread: boolean;
  onToggle: () => void;
  onRemove: (event: MouseEvent) => void;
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
        data-loose-end-remove={key}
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
  items: ChecklistQuestion[];
  commitments: ChecklistCommitment[];
  /** Sources are being read again; every row stays hidden. */
  checking: boolean;
  /** Saved history changed and the commitments were not read again yet. */
  unread: boolean;
  /** Where focus lands once the list is ready: one commitment's source, by
   * key, or the heading. */
  focusTarget: { key?: string } | null;
  /** Also told when the list went with what was pressed in it. */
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

  // A pressed button goes with its row, or with the list. Focus then moves
  // to the next row's button or the heading, unless the person moved it.
  const pressed = useRef<{ button: Element; next?: string } | null>(null);
  // The next row's button is then under the pointer and the focus. For this
  // long a second click in the same place and any key do nothing there.
  const keysQuietUntil = useRef(0);
  const buttonOf = (key?: string) =>
    [
      ...(panel.current?.querySelectorAll<HTMLElement>(
        '[data-loose-end-remove]',
      ) ?? []),
    ].find((button) => button.dataset.looseEndRemove === key);
  useLayoutEffect(() => {
    const was = pressed.current;
    if (!was || was.button.isConnected) return;
    pressed.current = null;
    keysQuietUntil.current = performance.now() + SETTLE_MS;
    settle();
    if (document.activeElement !== document.body) return;
    const target = buttonOf(was.next) ?? panel.current?.querySelector('h2');
    if (target) target.focus();
    else onFocusSettled(false);
  });
  const remove = (key: string, event: MouseEvent, run: () => void) => {
    // A key press reports no click count.
    if (!event.detail && performance.now() < keysQuietUntil.current) return;
    dropSecondPress(event.nativeEvent);
    const keys = [...items, ...commitments].map((item) => item.key);
    const at = keys.indexOf(key);
    pressed.current = {
      button: event.currentTarget,
      next: keys[at + 1] ?? keys[at - 1],
    };
    run();
  };
  const leave = (event: MouseEvent, run: () => void) => {
    dropSecondPress(event.nativeEvent);
    pressed.current = { button: event.currentTarget };
    run();
  };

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
      onKeyDown={dropHeldPresses}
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
              onClick={(event) => leave(event, onClearAll)}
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
            onClick={(event) => leave(event, onDismissNotice)}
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
                  data-loose-end-remove={item.key}
                  onClick={(event) =>
                    remove(item.key, event, () => onRemoveItem(item.key))
                  }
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
                      onRemove={(event) =>
                        remove(item.key, event, () =>
                          onRemoveCommitment(item.key),
                        )
                      }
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
