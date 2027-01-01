import { useEffect, useLayoutEffect, useRef, useState } from 'react';
import {
  openScreenReadingSettings,
  type ScreenReading,
} from '../lib/screenReading';
import { notMacos, usePlatform } from '../lib/platform';
import { SETTING_NOT_READ } from '../lib/savedSettings';
import {
  dropHeldPresses,
  dropSecondPress,
  focusQuietly,
  settle,
} from '../lib/secondPress';

/** Settings: read the text in the meeting window. **Allow** is the only place
 * that can make macOS ask for the permission; once decided, it is a switch. */
export function ScreenReadingSetting({
  reading: { setup, unread, retry, allow, set },
  cueProvider,
  live,
}: {
  reading: ScreenReading;
  /** The configured cue service, when one is selected. */
  cueProvider?: string | null;
  /** A session is running: turning it on waits for the next one. */
  live: boolean;
}) {
  const [busy, setBusy] = useState(false);
  const [error, setError] = useState('');
  const [nextSession, setNextSession] = useState(false);
  const started = useRef(false);
  const allowed = useRef(false);
  const control = useRef<HTMLInputElement>(null);
  const undecided = setup?.on === null;
  // The switch takes the place of Allow, and its focus.
  useLayoutEffect(() => {
    if (undecided || busy || !allowed.current) return;
    allowed.current = false;
    const at = document.activeElement;
    if (!at || at === document.body) focusQuietly(control.current);
  }, [undecided, busy]);

  const platform = usePlatform();
  // It is read at launch; opening Settings is the person's way to try again.
  useEffect(() => {
    if (unread) retry();
  }, []);

  // No other platform has a reader, so there is nothing to say there.
  if (unread && platform && !notMacos(platform))
    return (
      <section className="setting" aria-labelledby="screen-reading-title">
        <div>
          <h3 className="setting-heading" id="screen-reading-title">
            Read the meeting window
          </h3>
          <p>{SETTING_NOT_READ}</p>
        </div>
      </section>
    );
  if (!setup?.supported) return null;
  const needsAccess = setup.on === true && setup.access === 'notGranted';

  async function run(work: () => Promise<void>) {
    if (started.current) return;
    started.current = true;
    setBusy(true);
    setError('');
    try {
      await work();
    } catch (reason) {
      allowed.current = false;
      setError(
        typeof reason === 'string' && reason
          ? reason
          : 'The change was not confirmed. Try again.',
      );
    } finally {
      started.current = false;
      setBusy(false);
      settle();
    }
  }

  return (
    <section
      className="setting"
      aria-labelledby="screen-reading-title"
      onKeyDown={dropHeldPresses}
    >
      <div>
        <div className="setting-header">
          <h3 className="setting-heading" id="screen-reading-title">
            {undecided ? (
              'Read the meeting window'
            ) : (
              <label htmlFor="screen-reading">Read the meeting window</label>
            )}
          </h3>
          {!undecided && (
            <label className="switch-target">
              <input
                ref={control}
                id="screen-reading"
                type="checkbox"
                role="switch"
                aria-labelledby="screen-reading-title"
                aria-describedby="screen-reading-help"
                checked={setup.on === true}
                disabled={busy}
                onChange={(event) => {
                  const on = event.target.checked;
                  void run(async () => {
                    await set(on);
                    setNextSession(on && live);
                  });
                }}
              />
            </label>
          )}
        </div>
        <div id="screen-reading-help">
          <p>
            During a session, TalkQTE reads the text in the Google Meet or Zoom
            window on this Mac, so Ask can use what was shown. No picture is
            kept or sent.
          </p>
          <p>
            The text is saved with the meeting, unencrypted, and goes to{' '}
            {cueProvider ?? 'your cue provider'} only with a question you send.
            Other people’s screens can need their consent; telling them is up to
            you. In a browser, what is beside the call is read too: tabs at the
            side, a side panel or a second page.
          </p>
        </div>
        {/* Always there, so that a screen reader is told when it appears. */}
        <div role="status">
          {needsAccess && (
            <p className="screen-reading-access">
              <strong>macOS doesn’t allow it yet.</strong> If macOS shows a
              message, answer that first. Then, in System Settings → Privacy
              &amp; Security → Screen &amp; System Audio Recording, turn on
              TalkQTE. If it isn’t in that list, press <strong>+</strong> below
              the list and add it; System Audio Recording Only is not enough.
              Then quit and reopen TalkQTE.
            </p>
          )}
          {nextSession && live && setup.on === true && (
            <p>Starts with the next session.</p>
          )}
        </div>
        {needsAccess && (
          <button
            type="button"
            className="secondary-button screen-reading-allow"
            onClick={() => {
              setError('');
              openScreenReadingSettings().catch(() =>
                setError('Could not open System Settings.'),
              );
            }}
          >
            Open System Settings
          </button>
        )}
        {error && (
          <p role="alert" className="setting-error">
            {error}
          </p>
        )}
        {undecided && (
          <button
            type="button"
            className="secondary-button screen-reading-allow"
            aria-describedby="screen-reading-help"
            disabled={busy}
            onClick={(event) => {
              dropSecondPress(event.nativeEvent);
              allowed.current = true;
              void run(allow);
            }}
          >
            Allow
          </button>
        )}
        <details className="settings-more">
          <summary>Details</summary>
          <p>
            Allow uses the macOS permission Screen &amp; System Audio Recording.
            TalkQTE asks for it only here.
          </p>
          <p>
            TalkQTE reads Zoom, and Google Meet in Chrome, Edge, Brave, Firefox
            or Safari. It doesn’t read Teams, Webex, Tuple, Around or calls in
            other browsers. In a browser it looks at the whole browser window on
            this Mac, keeps only text below the browser’s own bar, and only
            while that bar shows a meet.google.com address. So nothing is read
            in full screen without the bar. If it can’t tell which window is the
            call, it reads none.
          </p>
          <p>
            It reads once the window holds still. It can’t tell a slide from the
            rest of that window: something shared by mistake, chat and names can
            be read too, and words can be misread. Remove any screen in Ask or
            in the saved meeting. Cues, the live list, meeting notes and exports
            don’t use the text.
          </p>
          <p>
            You can turn it off for one session in Ask. Turning it off here
            stops it at once, and keeps what was already read.
          </p>
        </details>
      </div>
    </section>
  );
}
