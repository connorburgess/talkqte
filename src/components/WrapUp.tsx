import { useId, useLayoutEffect, useRef } from 'react';
import { dropSecondPress } from '../lib/secondPress';
import { meetingDate } from '../lib/meetingHistory';
import { lineSpeaker } from '../lib/speakerMerges';
import { clockTime } from '../lib/types';
import type { SavedMark, UntickedChecklist } from '../lib/wrapUp';
import type { KeptMeeting } from '../lib/meetingHistory';
import './saved-marks.css';
import './session-loose-ends.css';
import './wrap-up.css';

/** As long as lib/secondPress.ts ignores a second click in the same place. */
const CARRY_SETTLE_MS = 500;

/** What the call left behind, on the ended session screen beside its topics:
 * the lines the person marked, read from the saved meeting, and the checklist
 * rows they never ticked. Each part shows only when it has something. It asks
 * nothing, and never ends, restarts or changes a session. */
export function WrapUp({
  meeting,
  marks,
  unticked,
  checking,
  unread,
  notice,
  onOpenMark,
  onCarry,
}: {
  meeting: KeptMeeting | null;
  marks: SavedMark[];
  unticked: UntickedChecklist | null;
  /** The rows are being read again for the first time; they stay hidden. */
  checking: boolean;
  /** Rows made from a marked line that are being read again: the line's
   * words are neither shown nor named until that read has answered. */
  unread: ReadonlySet<string>;
  /** Says that a row left, without a title, name or quote. */
  notice: string;
  onOpenMark: (index: number) => void;
  /** `last` when no row is left here, so focus can follow it. */
  onCarry: (key: string, last: boolean) => void;
}) {
  const id = useId();
  const list = useRef<HTMLUListElement>(null);
  // The pressed button goes with its row; focus then moves to a neighbour's.
  // A row whose carry was refused stays, and so does focus.
  const focusNext = useRef<{ from: string; to: string } | null>(null);
  // Carrying a row puts the next row's action under the pointer and under
  // the keyboard focus, so one intent could carry two. For this long after
  // a carry, a second click in the same place and any key press do nothing;
  // a click elsewhere, and a press after it, are meant.
  const keysQuietUntil = useRef(0);
  useLayoutEffect(() => {
    const move = focusNext.current;
    const buttons = [...(list.current?.querySelectorAll('button') ?? [])];
    const of = (key?: string) =>
      buttons.find((button) => button.dataset.carryKey === key);
    if (!move || of(move.from)) return;
    focusNext.current = null;
    // Focus the person has moved elsewhere meanwhile is theirs.
    if (document.activeElement === document.body) of(move.to)?.focus();
  });
  const rows = unticked
    ? [
        ...unticked.questions.map((item) => ({
          key: item.key,
          text: item.text,
          held: false,
          source: item.meetingTitle,
        })),
        ...unticked.commitments.map(({ key, record }) => ({
          key,
          text: record.correction.text ?? record.quotedText,
          held: unread.has(key) && !record.correction.text,
          source: `${record.meetingTitle} · ${meetingDate(record.meetingStartedAtMs)}`,
        })),
      ]
    : [];
  return (
    <>
      {meeting && marks.length > 0 && (
        <section
          className="wrap-up saved-marks"
          aria-labelledby={`${id}-marks`}
        >
          <div className="companion-heading">
            <h2 id={`${id}-marks`}>Marks</h2>
            <span className="companion-state-tag">{marks.length}</span>
          </div>
          <ul>
            {marks.map(({ line, index }) => {
              const speaker = lineSpeaker(
                line,
                meeting.speakerNames,
                meeting.speakerMerges,
              );
              return (
                <li key={index}>
                  <button
                    type="button"
                    className="saved-mark-line"
                    onClick={() => onOpenMark(index)}
                  >
                    <time>{clockTime(line.atMs)}</time>
                    <span>
                      {speaker && <strong>{speaker}</strong>} {line.text}
                    </span>
                  </button>
                </li>
              );
            })}
          </ul>
        </section>
      )}
      {(rows.length > 0 || notice) && (
        <section
          className="wrap-up saved-marks"
          aria-labelledby={`${id}-unticked`}
        >
          <div className="companion-heading">
            <h2 id={`${id}-unticked`}>Not ticked</h2>
            {!checking && (
              <span className="companion-state-tag">{rows.length}</span>
            )}
          </div>
          {notice && (
            <p role="status" className="wrap-up-notice">
              {notice}
            </p>
          )}
          {rows.length > 0 && (
            // Hidden, not removed, so nothing under the list moves.
            <ul ref={list} className={checking ? 'is-checking' : undefined}>
              {rows.map((row, index) => (
                <li key={row.key} className="wrap-up-unticked">
                  <span className="loose-ends-text-wrap">
                    <span
                      className={`loose-ends-text${row.held ? ' is-unread' : ''}`}
                    >
                      {row.text}
                    </span>
                    <span className="loose-ends-source">{row.source}</span>
                  </span>
                  <button
                    type="button"
                    className="text-button wrap-up-carry"
                    aria-label={
                      row.held
                        ? 'Carry to next call'
                        : `Carry to next call: ${row.text}`
                    }
                    data-carry-key={row.key}
                    onKeyDown={(event) => {
                      // A held key repeats onto the row that takes focus.
                      if (event.repeat) event.preventDefault();
                    }}
                    onClick={(event) => {
                      const now = performance.now();
                      // A key press reports no click count.
                      if (!event.detail) {
                        if (now < keysQuietUntil.current) return;
                      } else dropSecondPress(event.nativeEvent);
                      keysQuietUntil.current = now + CARRY_SETTLE_MS;
                      const next = rows[index + 1] ?? rows[index - 1];
                      focusNext.current = next && {
                        from: row.key,
                        to: next.key,
                      };
                      onCarry(row.key, !next);
                    }}
                  >
                    Carry to next call
                  </button>
                </li>
              ))}
            </ul>
          )}
        </section>
      )}
    </>
  );
}
