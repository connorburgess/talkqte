import { useLayoutEffect, useRef, useState } from 'react';
import {
  stopScreenReading,
  type ScreenReadingState,
} from '../lib/screenReading';
import {
  dropHeldPresses,
  dropSecondPress,
  focusQuietly,
  settle,
} from '../lib/secondPress';

const LINES: Record<Exclude<ScreenReadingState, 'reading'>, string> = {
  looking: 'No Google Meet or Zoom window found yet, so nothing is read.',
  unsure: 'More than one window could be the meeting, so none is read.',
  noAccess:
    'macOS doesn’t allow reading the meeting window. See Settings → Capture & prompts.',
  failed: 'Reading the meeting window failed, so it is off for this session.',
  stopped: 'The meeting window is no longer read in this session.',
};

/** Whether the meeting window is being read, in one line under Ask. Only
 * turning it off is announced: nothing here interrupts a call. */
export function ScreenReadingLine({
  session,
  state,
  kept,
}: {
  session: string;
  state: ScreenReadingState;
  kept: number;
}) {
  const group = useRef<HTMLDivElement>(null);
  const [turnedOff, setTurnedOff] = useState(false);
  const [busy, setBusy] = useState(false);
  const [error, setError] = useState('');
  const started = useRef(false);
  const hadFocus = useRef(false);
  // The button can also go by itself: access is withdrawn, or reading fails.
  const [button] = useState(() => (element: HTMLButtonElement | null) => {
    if (!element) return;
    return () => {
      hadFocus.current = document.activeElement === element;
    };
  });
  const now = turnedOff ? 'stopped' : state;
  // Reading can still begin in these two, so it can be turned off there too.
  const canStop = now === 'reading' || now === 'looking' || now === 'unsure';
  useLayoutEffect(() => {
    if (canStop || !hadFocus.current) return;
    hadFocus.current = false;
    const at = document.activeElement;
    if (!at || at === document.body) focusQuietly(group.current);
  }, [canStop]);

  const stop = async (press: Event) => {
    if (started.current) return;
    started.current = true;
    dropSecondPress(press);
    setBusy(true);
    setError('');
    try {
      await stopScreenReading(session);
      setTurnedOff(true);
    } catch (reason) {
      started.current = false;
      setError(
        `Not turned off. ${typeof reason === 'string' && reason ? reason : 'Try again.'}`,
      );
    } finally {
      setBusy(false);
      settle();
    }
  };

  return (
    <div
      ref={group}
      className="screen-reading-line"
      role="group"
      aria-label="Meeting window"
      tabIndex={-1}
      data-screen-reading={now}
      onKeyDown={dropHeldPresses}
    >
      <div>
        {now !== 'stopped' && (
          <p>
            {now === 'reading'
              ? `Reading the meeting window on this Mac · ${kept || 'no'} ${kept === 1 ? 'screen' : 'screens'}`
              : LINES[now]}
          </p>
        )}
        <p role="status">{now === 'stopped' && LINES.stopped}</p>
        {error && <p role="alert">{error}</p>}
      </div>
      {canStop && (
        <button
          ref={button}
          type="button"
          className="text-button"
          data-stops
          aria-disabled={busy}
          onClick={(event) => void stop(event.nativeEvent)}
        >
          Turn off for this session
        </button>
      )}
    </div>
  );
}
