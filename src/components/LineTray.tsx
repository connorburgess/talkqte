import { useEffect, useRef, useState, type MouseEvent } from 'react';
import { X } from 'lucide-react';
import { TRAY_LIMIT, type LineTrayState, type TrayLine } from '../lib/lineTray';
import { meetingDate } from '../lib/meetingHistory';
import { clockTime } from '../lib/types';
import { dropHeldPress } from '../lib/secondPress';
import { PLACES } from './MeetingSearchHits';
import './line-tray.css';

/** Identifies a row's button, so Back can return focus to it. */
export const trayRowKey = (key: string) => `tray:${key}`;

/** Lines chosen from search results, oldest meeting first. In memory only.
 * `checkKey` changes whenever saved meetings may have; until the lines have
 * been read again their words are held back and their room is kept. */
export function LineTray({
  tray,
  checkKey,
  onOpen,
  onTakeOff,
  onEmpty,
  onDismiss,
  buttonRef,
}: {
  tray: LineTrayState;
  checkKey: string;
  onOpen: (row: TrayLine, event: MouseEvent) => void;
  onTakeOff: (row: TrayLine, event: MouseEvent) => void;
  onEmpty: (event: MouseEvent) => void;
  onDismiss: (event: MouseEvent) => void;
  buttonRef: (key: string, node: HTMLButtonElement | null) => void;
}) {
  const { lines, leftText, open, check, dismissLeft } = tray;
  const [checkedFor, setCheckedFor] = useState<string | null>(null);
  useEffect(() => {
    let current = true;
    void check().then(() => {
      if (current) setCheckedFor(checkKey);
    });
    return () => {
      current = false;
    };
  }, [check, checkKey]);
  // Said once: a sentence that was on screen is gone on the next visit.
  const saying = useRef(leftText);
  useEffect(() => {
    saying.current = leftText;
  }, [leftText]);
  useEffect(
    () => () => {
      if (saying.current) dismissLeft();
    },
    [dismissLeft],
  );
  const checking = checkedFor !== checkKey;

  return (
    <section
      className={`line-tray${checking ? ' is-checking' : ''}`}
      aria-labelledby="line-tray-heading"
      aria-busy={checking}
    >
      <div className="line-tray-head">
        <h2 id="line-tray-heading" tabIndex={-1}>
          {lines.length ? `Tray (${lines.length})` : 'Tray'}
        </h2>
        {lines.length > 0 && (
          <div className="line-tray-actions">
            <button
              type="button"
              className="text-button"
              aria-expanded={open}
              aria-controls="line-tray-lines"
              onKeyDown={dropHeldPress}
              onClick={() => tray.setOpen(!open)}
            >
              {open ? 'Hide lines' : 'Show lines'}
            </button>
            <button type="button" className="text-button" onClick={onEmpty}>
              Empty tray
            </button>
          </div>
        )}
      </div>
      {lines.length > 0 && (
        <p className="history-help">
          {lines.length >= TRAY_LIMIT &&
            `The tray is full: ${TRAY_LIMIT} lines is the most it holds. `}
          The tray isn’t saved. Quitting TalkQTE empties it.
        </p>
      )}
      <div role="status" className="line-tray-left">
        {leftText && (
          <>
            <p>{leftText}</p>
            <button type="button" className="text-button" onClick={onDismiss}>
              Dismiss
            </button>
          </>
        )}
      </div>
      <ol
        id="line-tray-lines"
        className="line-tray-lines"
        aria-label="Lines in the tray, oldest first"
        hidden={!open || !lines.length}
      >
        {lines.map((row) => (
          <li key={row.key} data-tray-row={row.key}>
            <button
              ref={(node) => buttonRef(trayRowKey(row.key), node)}
              type="button"
              className="history-hit"
              aria-label={checking ? 'Checking this line' : undefined}
              onClick={(event) => onOpen(row, event)}
            >
              <span className="line-tray-meeting">
                <span className="line-tray-title">{row.title}</span>
                <span className="history-hit-place">
                  <span>{meetingDate(row.startedAtMs)}</span>
                  {row.place !== 'transcript' && (
                    <span>{PLACES[row.place]}</span>
                  )}
                  {row.speaker && <span>{row.speaker}</span>}
                  {row.atMs !== undefined && <time>{clockTime(row.atMs)}</time>}
                  {row.echo && <span className="history-tag">Likely echo</span>}
                </span>
              </span>
              <span className="history-hit-text">{row.text}</span>
            </button>
            <button
              type="button"
              className="icon-button line-tray-off"
              aria-label={
                checking ? 'Take off tray' : `Take off tray: ${row.text}`
              }
              title="Take off tray"
              // A held key would repeat onto the row that takes focus.
              onKeyDown={dropHeldPress}
              onClick={(event) => onTakeOff(row, event)}
            >
              <X size={15} aria-hidden="true" />
            </button>
          </li>
        ))}
      </ol>
    </section>
  );
}
