import { Square } from 'lucide-react';
import { useCallback, useEffect, useRef, useState } from 'react';
import type { HistoryAvailability } from '../lib/meetingHistory';
import { thisDevice, usePlatform } from '../lib/platform';

/** The notebook's only way to end a live session by hand. Ending is
 * deliberate: Stop live session asks first, and the safe answer has focus,
 * so a stray Enter or click keeps the meeting going. The dock has no Stop. */
export function EndSessionControl({
  disabled,
  stopRef,
  history,
  confirmRequest = 0,
  onEnd,
}: {
  disabled: boolean;
  stopRef: (node: HTMLButtonElement | null) => void;
  /** Whether a saved meeting can be written; null while unknown. */
  history: HistoryAvailability | null;
  /** Counts the menu bar's Stop session… requests; each opens the question. */
  confirmRequest?: number;
  onEnd: () => void;
}) {
  const platform = usePlatform();
  const [confirming, setConfirming] = useState(false);
  // Only a request made while this session's control is shown opens it;
  // one left from an earlier session never does.
  const seenRequest = useRef(confirmRequest);
  useEffect(() => {
    if (confirmRequest === seenRequest.current) return;
    seenRequest.current = confirmRequest;
    setConfirming(true);
  }, [confirmRequest]);
  const stopButton = useRef<HTMLButtonElement | null>(null);
  const keepButton = useRef<HTMLButtonElement | null>(null);
  const returnFocus = useRef(false);
  useEffect(() => {
    if (confirming) keepButton.current?.focus();
    else if (returnFocus.current) {
      returnFocus.current = false;
      stopButton.current?.focus();
    }
  }, [confirming]);
  // Stable, so React does not detach and reattach it on every render.
  const attachStop = useCallback(
    (node: HTMLButtonElement | null) => {
      stopButton.current = node;
      stopRef(node);
    },
    [stopRef],
  );
  const keepGoing = () => {
    returnFocus.current = true;
    setConfirming(false);
  };
  const saved =
    history === 'on'
      ? 'the transcript so far is saved to Meetings'
      : history === null
        ? 'the transcript so far is saved to Meetings if meeting history is available'
        : `nothing is saved, because meeting history is not available on ${thisDevice(platform)}`;
  return (
    <div className="end-session">
      {/* A plain button, never aria-expanded: Windows UI Automation then
          gives it Invoke, not ExpandCollapse alone, so assistive and
          automated tools can press it. Focus moves into the question it
          opens, which names itself. */}
      <button
        ref={attachStop}
        type="button"
        className="secondary-button"
        disabled={disabled}
        onClick={() => setConfirming(true)}
      >
        <Square size={14} aria-hidden="true" />
        Stop live session
      </button>
      {confirming && (
        <div
          id="end-session-confirm"
          className="end-session-confirm"
          role="group"
          aria-labelledby="end-session-title"
          aria-describedby="end-session-detail"
          onKeyDown={(event) => {
            if (event.key === 'Escape') {
              event.stopPropagation();
              keepGoing();
            }
          }}
        >
          <p id="end-session-title" className="end-session-title">
            End this meeting?
          </p>
          <p id="end-session-detail" className="end-session-detail">
            Transcription and cues stop for the rest of the call, and {saved}.
            To stop cues only, use Pause cues: the transcript keeps going.
          </p>
          <div className="end-session-actions">
            <button
              ref={keepButton}
              type="button"
              className="secondary-button"
              onClick={keepGoing}
            >
              Keep the meeting going
            </button>
            <button
              type="button"
              className="secondary-button end-session-end"
              disabled={disabled}
              onClick={() => {
                setConfirming(false);
                // Focus goes back to Stop, so it can move on to Start once
                // the session has ended, as it always has.
                stopButton.current?.focus();
                onEnd();
              }}
            >
              {history === 'on' ? 'End and save' : 'End meeting'}
            </button>
          </div>
        </div>
      )}
    </div>
  );
}
