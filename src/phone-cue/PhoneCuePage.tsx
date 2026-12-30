import { useEffect, useLayoutEffect, useRef, useState } from 'react';
import { CueCard, cueAnnouncement } from '../components/Question';
import {
  CUE_MS,
  dismiss,
  hold,
  resume,
  SCENES,
  settle,
  showScene,
  type PhoneCue,
} from './cueClock';

/** How often the time line is redrawn. Missing a tick loses nothing: every
 * look reads the clock. */
const TICK_MS = 250;

function describe(state: PhoneCue) {
  if (!state.cue)
    return state.gone === 'dismissed'
      ? 'No cue. The last one was dismissed.'
      : 'No cue. The last one expired and will not come back.';
  if (state.cue.resolvedBy)
    return 'A held cue with a later answer. It stays until it is dismissed.';
  if (state.cue.held) return 'A held cue. It stays until it is dismissed.';
  return `${
    state.scene === 'long' ? 'A long cue' : 'A new cue'
  }. It goes after ${CUE_MS / 1000} seconds unless it is held.`;
}

/**
 * Development only: one invented cue in the companion's card at phone size,
 * for the experiment in docs/mobile.md. It imports no bridge and calls no
 * Tauri command; the cue, its timing and every state come from this file's
 * folder. The card is the app's own; only the controls under it are new,
 * and they are for testing.
 */
export function PhoneCuePage() {
  const [state, setState] = useState(() => showScene(null, 'new', Date.now()));
  const [shownAgain, setShownAgain] = useState(0);
  const stage = useRef<HTMLElement>(null);

  const timed = !!state.cue && state.expiresAt !== null;
  useEffect(() => {
    if (!timed) return;
    const tick = setInterval(
      () => setState((now) => settle(now, Date.now())),
      TICK_MS,
    );
    return () => clearInterval(tick);
  }, [timed]);

  // Hidden, suspended or put in the back-forward cache: the card is covered
  // at once, so the picture the browser keeps holds no cue. Shown again:
  // the clock is read before the card is uncovered, so a cue whose time has
  // passed is never drawn again.
  useEffect(() => {
    const cover = () => stage.current?.setAttribute('data-away', '');
    const back = () => {
      setState((now) => resume(now, Date.now()));
      setShownAgain((count) => count + 1);
    };
    const onVisibility = () =>
      document.visibilityState === 'hidden' ? cover() : back();
    document.addEventListener('visibilitychange', onVisibility);
    window.addEventListener('pagehide', cover);
    window.addEventListener('pageshow', back);
    return () => {
      document.removeEventListener('visibilitychange', onVisibility);
      window.removeEventListener('pagehide', cover);
      window.removeEventListener('pageshow', back);
    };
  }, []);
  useLayoutEffect(() => {
    if (document.visibilityState !== 'hidden')
      stage.current?.removeAttribute('data-away');
  }, [shownAgain]);

  return (
    <main className="phone-cue-page">
      <section
        ref={stage}
        className="phone-cue-shell floating-surface"
        aria-label="Meeting companion"
      >
        <CueCard
          key={state.epoch}
          cue={state.cue}
          size="standard"
          announce={false}
          compact
          busy={false}
          onHold={() => setState(hold)}
          onDismiss={() => setState(dismiss)}
          empty={<p className="phone-cue-empty">No cue right now.</p>}
        />
      </section>
      {/* Says a cue once, when it arrives; a cue that has gone leaves it
          empty, and nothing here repeats. */}
      <p className="phone-cue-said" role="status">
        {state.cue ? cueAnnouncement(state.cue) : ''}
      </p>
      <section className="phone-cue-controls" aria-labelledby="phone-cue-h">
        <h1 id="phone-cue-h">Test controls</h1>
        <p>
          For testing only: these are not part of the cue. The cue is invented,
          and this page is not connected to a meeting, a session or the desktop
          app.
        </p>
        <div className="phone-cue-states" role="group" aria-label="Cue state">
          {SCENES.map(({ scene, label }) => (
            <button
              key={scene}
              type="button"
              className="secondary-button"
              aria-pressed={state.scene === scene}
              onClick={() =>
                setState((now) => showScene(now, scene, Date.now()))
              }
            >
              {label}
            </button>
          ))}
        </div>
        <p className="phone-cue-status" data-testid="phone-cue-status">
          {describe(state)}
        </p>
      </section>
    </main>
  );
}
