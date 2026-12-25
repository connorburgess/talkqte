import { useEffect, useRef, useState } from 'react';
import { usePlatform } from '../lib/platform';
import {
  cancelMeetNamesCheck,
  checkMeetNames,
  MEET_NAMES_MAX_NAME,
  MEET_NAMES_PAUSE_SECONDS,
  meetNamesCheckAvailable,
  onMeetNamesPhase,
  requestMeetNamesAccess,
  type MeetNamesAccess,
  type MeetNamesFindings,
  type MeetNamesOutcome,
  type MeetNamesPhase,
  type MeetNamesRefusal,
  type ReadingStats,
} from '../lib/meetNamesCheck';

const FAILED = 'The check could not finish. Try again.';

function message(reason: unknown): string {
  return typeof reason === 'string'
    ? reason
    : reason instanceof Error
      ? reason.message
      : FAILED;
}

const REFUSED: Record<Exclude<MeetNamesRefusal, 'permissionNeeded'>, string> = {
  chromeNotRunning:
    'Google Chrome is not running, so nothing was read. Join the Meet call in Chrome, then check again.',
  noWindow:
    'Chrome has no window to read. Open the Meet call in a Chrome window, then check again.',
  notMeet:
    'Chrome’s front window is not showing a Google Meet call, so its text was not read. Bring the Meet tab to the front in Chrome, then check again.',
  unavailable: 'This check is in the macOS app only.',
  cancelled: 'Check stopped. Nothing was kept.',
};

const PHASE: Record<MeetNamesPhase, string> = {
  first: 'Reading 1 of 2. Keep one person talking.',
  pause: `Now change who is talking. Reading again in ${MEET_NAMES_PAUSE_SECONDS} seconds.`,
  second: 'Reading 2 of 2.',
};

const number = (value: number) => value.toLocaleString('en-US');
const plural = (value: number, one: string, many: string) =>
  `${number(value)} ${value === 1 ? one : many}`;
const seconds = (millis: number) => `${(millis / 1000).toFixed(2)} s`;

function reading(stats: ReadingStats): string {
  return `${seconds(stats.millis)} (${plural(stats.elements, 'element', 'elements')}, ${number(stats.texts)} with text${stats.complete ? '' : '; stopped at its limit before the end'})`;
}

function nameLine({ name }: MeetNamesFindings): string {
  if (name.first === 0 && name.second === 0)
    return 'Not found in either reading.';
  const where = name.roles
    .map(({ role, count }) => `${role} × ${number(count)}`)
    .join(', ');
  return `Found ${plural(name.first, 'time', 'times')} in the first reading and ${plural(name.second, 'time', 'times')} in the second: ${number(name.alone)} as an element’s whole text, ${number(name.withOtherWords)} with other words. In ${where}.`;
}

function changeLine({ changes }: MeetNamesFindings): string {
  if (changes.appeared === 0 && changes.disappeared === 0)
    return 'Nothing changed between the two readings.';
  return `${plural(changes.appeared, 'piece', 'pieces')} of text appeared and ${number(changes.disappeared)} went away; ${number(changes.withName)} of them ${changes.withName === 1 ? 'includes' : 'include'} the name.`;
}

function guessLine({ guess }: MeetNamesFindings): string {
  if (guess.tiles === 0) return 'It recognised no participant tiles.';
  return `It recognised ${plural(guess.tiles, 'participant tile', 'participant tiles')}, with ${number(guess.speakingFirst)} marked as speaking in the first reading and ${number(guess.speakingSecond)} in the second.`;
}

/** Settings → Check what Google Meet shows. A one-time check for a planned
 * feature: does Chrome let another app see the names in a Meet call, and
 * who is talking? Nothing happens until Check is pressed; mounting asks
 * Rust nothing. The result is numbers and role identifiers, never text from
 * the window (src-tauri/src/meet_names/check.rs). macOS only. */
export function MeetNamesCheck() {
  const platform = usePlatform();
  const [name, setName] = useState('');
  const [busy, setBusy] = useState(false);
  const [phase, setPhase] = useState<MeetNamesPhase | null>(null);
  const [outcome, setOutcome] = useState<MeetNamesOutcome | null>(null);
  const [access, setAccess] = useState<MeetNamesAccess | null>(null);
  const [asking, setAsking] = useState(false);
  const [error, setError] = useState('');
  const running = useRef(false);

  // A check still running when Settings goes away is stopped.
  useEffect(
    () => () => {
      if (running.current) void cancelMeetNamesCheck().catch(() => {});
    },
    [],
  );

  if (!meetNamesCheckAvailable || platform?.os !== 'macos') return null;

  async function run() {
    const wanted = name.trim();
    setOutcome(null);
    setAccess(null);
    if (!wanted) {
      setError('Enter a name shown in the call first.');
      return;
    }
    setError('');
    setBusy(true);
    running.current = true;
    let unlisten: (() => void) | null = null;
    try {
      unlisten = await onMeetNamesPhase(setPhase);
      setOutcome(await checkMeetNames(wanted));
    } catch (reason) {
      setError(message(reason));
    } finally {
      unlisten?.();
      running.current = false;
      setPhase(null);
      setBusy(false);
    }
  }

  async function ask() {
    setAsking(true);
    setError('');
    try {
      setAccess(await requestMeetNamesAccess());
    } catch (reason) {
      setError(message(reason));
    } finally {
      setAsking(false);
    }
  }

  const found = outcome?.outcome === 'read' ? outcome : null;
  const refusal =
    outcome && outcome.outcome !== 'read' ? outcome.outcome : null;

  return (
    <section className="setting" aria-labelledby="meet-names-check-heading">
      <div>
        <h3 className="setting-heading" id="meet-names-check-heading">
          Check what Google Meet shows
        </h3>
        <p id="meet-names-check-help">
          A one-time check for a planned feature: naming speakers from the names
          Google Meet shows. During a Meet call in Chrome, type a name shown in
          the call and press Check. TalkQTE reads the text of Chrome’s front
          window twice, {MEET_NAMES_PAUSE_SECONDS} seconds apart, and tells you
          only whether that name was there, whether anything changed, and how
          long it took. Nothing is read unless you press Check, and nothing is
          saved, sent or logged. Not available during a live session.
        </p>
        {busy && (
          <p className="small muted" role="status">
            {phase ? PHASE[phase] : 'Starting…'}
          </p>
        )}
        {error && (
          <p role="alert" className="setting-error">
            {error}
          </p>
        )}
        {refusal && refusal !== 'permissionNeeded' && (
          <p role="status" data-meet-names-outcome={refusal}>
            {REFUSED[refusal]}
          </p>
        )}
        {refusal === 'permissionNeeded' && (
          <div
            className="meet-names-permission"
            role="group"
            aria-labelledby="meet-names-permission-heading"
            data-meet-names-outcome="permissionNeeded"
          >
            <h4 id="meet-names-permission-heading">
              This check needs the macOS Accessibility permission
            </h4>
            <p>
              Nothing was read. With this permission, macOS lets TalkQTE read
              what other apps show in their windows. TalkQTE uses it only when
              you press Check, only on Chrome’s front window, and only when that
              window shows a Google Meet call. What it reads stays on this Mac
              and is not saved, sent or logged.
            </p>
            <p>
              macOS words its request as letting TalkQTE “control this
              computer”. TalkQTE only reads: it never clicks, types or changes
              anything in another app. You can turn the permission off again in
              System Settings → Privacy &amp; Security → Accessibility.
            </p>
            <button
              type="button"
              className="secondary-button"
              disabled={asking}
              onClick={() => void ask()}
            >
              Ask macOS for access
            </button>
            {access === 'asked' && (
              <p role="status">
                macOS was asked. Turn on TalkQTE in System Settings → Privacy
                &amp; Security → Accessibility, then press Check again. If macOS
                showed nothing, open that page yourself.
              </p>
            )}
            {access === 'granted' && (
              <p role="status">Allowed. Press Check again.</p>
            )}
            {access === 'unavailable' && (
              <p role="status">{REFUSED.unavailable}</p>
            )}
          </div>
        )}
        {found && (
          <>
            <ul className="permission-check-list" aria-label="Meet names check">
              <li>
                <strong>Name:</strong> {nameLine(found)}
              </li>
              <li>
                <strong>Changes:</strong> {changeLine(found)}
              </li>
              <li>
                <strong>Time:</strong> first reading {reading(found.first)},
                second {reading(found.second)}.
              </li>
              <li>
                <strong>TalkQTE’s untested guess at Meet’s layout:</strong>{' '}
                {guessLine(found)}
              </li>
            </ul>
            <p className="small muted">
              These four lines are all the check kept. They hold no text from
              the window.
            </p>
          </>
        )}
      </div>
      <div className="setting-control">
        <label htmlFor="meet-names-check-name">A name shown in the call</label>
        <input
          id="meet-names-check-name"
          type="text"
          value={name}
          maxLength={MEET_NAMES_MAX_NAME}
          autoComplete="off"
          spellCheck={false}
          aria-describedby="meet-names-check-help"
          readOnly={busy}
          onChange={(e) => setName(e.target.value)}
          onKeyDown={(e) => {
            if (
              e.key === 'Enter' &&
              !e.nativeEvent.isComposing &&
              e.keyCode !== 229
            )
              void run();
          }}
        />
        {busy ? (
          <button
            type="button"
            className="secondary-button"
            onClick={() => void cancelMeetNamesCheck().catch(() => {})}
          >
            Stop check
          </button>
        ) : (
          <button
            type="button"
            className="secondary-button"
            onClick={() => void run()}
          >
            Check
          </button>
        )}
      </div>
    </section>
  );
}
