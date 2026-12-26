import { useEffect, useRef, useState } from 'react';
import { usePlatform } from '../lib/platform';
import { dropHeldPresses, dropSecondPress } from '../lib/secondPress';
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

/** As long as lib/secondPress.ts ignores a second click in the same place. */
const SETTLE_MS = 500;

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
  noPage:
    'Chrome’s front window gave TalkQTE no web page to look at, so nothing was read. Bring the Meet tab to the front and check once more. If this repeats, Chrome is not showing its pages to other apps.',
  noPageAddress:
    'Chrome gave no address for the page in its front window, so TalkQTE could not tell whether it is Google Meet and did not read its text.',
  notMeet:
    'The page in Chrome’s front window is not on Google Meet (meet.google.com), so its text was not read. Bring the Meet tab to the front in Chrome, then check again.',
  noTimeLimit:
    'macOS would not set a time limit on TalkQTE’s requests to Chrome, so nothing was read.',
  unavailable: 'This check is in the macOS app only.',
  cancelled: 'Check stopped. Nothing was kept.',
};

const PERMISSION_HEADING =
  'This check needs the macOS Accessibility permission';
const ASKED =
  'macOS was asked. Turn on TalkQTE in System Settings → Privacy & Security → Accessibility, then press Check again. If macOS showed nothing, open that page yourself.';
const ALLOWED = 'Allowed. Press Check again.';
const STILL_NO_ACCESS =
  'macOS still reports no access. If TalkQTE is already turned on in System Settings → Privacy & Security → Accessibility, quit TalkQTE, open it again, and check again.';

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
  const gap =
    stats.failed > 0
      ? `; ${plural(stats.failed, 'request', 'requests')} to Chrome failed or timed out, so part of the page is missing`
      : stats.complete
        ? ''
        : '; stopped at its limit before the end';
  return `${seconds(stats.millis)} (${plural(stats.elements, 'element', 'elements')}, ${number(stats.texts)} with text${gap})`;
}

const partial = ({ first, second }: MeetNamesFindings) =>
  !first.complete || !second.complete;

function nameLine(found: MeetNamesFindings): string {
  const { name } = found;
  if (name.first === 0 && name.second === 0)
    return `Not found in either reading.${partial(found) ? ' A reading was cut short, so the name may have been missed.' : ''} The page before you join counts as Google Meet too, so check from inside the call.`;
  const where = name.roles
    .map(({ role, count }) => `${role} × ${number(count)}`)
    .join(', ');
  return `Found ${plural(name.first, 'time', 'times')} in the first reading and ${plural(name.second, 'time', 'times')} in the second: ${number(name.alone)} as an element’s whole text, ${number(name.withOtherWords)} with other words. In ${where}.`;
}

function changeLine(found: MeetNamesFindings): string {
  const { changes } = found;
  const caution = partial(found)
    ? ' A reading was cut short, so text that seems to have appeared or gone away may only have been missed.'
    : '';
  if (changes.appeared === 0 && changes.disappeared === 0)
    return `Nothing changed between the two readings.${caution}`;
  return `${plural(changes.appeared, 'piece', 'pieces')} of text appeared and ${number(changes.disappeared)} went away; ${number(changes.withName)} of them ${changes.withName === 1 ? 'includes' : 'include'} the name.${caution}`;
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
  // macOS was asked for access at some point since Settings opened.
  const [askedBefore, setAskedBefore] = useState(false);
  const running = useRef(false);
  // Stop check takes the place and the focus of Check. For this long after
  // Check, a second press of the same double press does not stop it.
  const keysQuietUntil = useRef(0);

  // A check still running when Settings goes away is stopped.
  useEffect(
    () => () => {
      if (running.current) void cancelMeetNamesCheck().catch(() => {});
    },
    [],
  );

  if (!meetNamesCheckAvailable || platform?.os !== 'macos') return null;

  async function run() {
    // One check at a time. Enter in the name field reaches here while a
    // check runs; starting again would lose track of the running one.
    if (running.current) return;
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
      const reply = await requestMeetNamesAccess();
      setAccess(reply);
      if (reply === 'asked') setAskedBefore(true);
    } catch (reason) {
      setError(message(reason));
    } finally {
      setAsking(false);
    }
  }

  const found = outcome?.outcome === 'read' ? outcome : null;
  const refusal =
    outcome && outcome.outcome !== 'read' ? outcome.outcome : null;
  const guess = found ? guessLine(found) : '';

  // What a screen reader is told. One element that is always there and
  // whose text changes, so each step, refusal and result is announced.
  // Errors are announced by their own alert.
  let announcement = '';
  if (busy) announcement = phase ? PHASE[phase] : 'Starting…';
  else if (refusal === 'permissionNeeded')
    announcement =
      access === 'asked'
        ? ASKED
        : access === 'granted'
          ? ALLOWED
          : access === 'unavailable'
            ? REFUSED.unavailable
            : `${PERMISSION_HEADING}. Nothing was read.${askedBefore ? ` ${STILL_NO_ACCESS}` : ''} The details and a button to ask macOS follow.`;
  else if (refusal) announcement = REFUSED[refusal];
  else if (found)
    announcement = `Check finished. Name: ${nameLine(found)} Changes: ${changeLine(found)} Time: first reading ${reading(found.first)}, second ${reading(found.second)}. TalkQTE’s untested guess at Meet’s layout: ${guess}`;

  return (
    <section
      className="setting"
      aria-labelledby="meet-names-check-heading"
      onKeyDown={dropHeldPresses}
    >
      <div>
        <h3 className="setting-heading" id="meet-names-check-heading">
          Check what Google Meet shows
        </h3>
        <p id="meet-names-check-help">
          During a Meet call in Chrome, type a name shown in the call and press
          Check. TalkQTE then reads that page’s text; nothing is saved, sent or
          logged.
        </p>
        <details className="settings-more">
          <summary>Details</summary>
          <p>
            A one-time check for a planned feature: naming speakers from the
            names Google Meet shows. TalkQTE reads the text of the Meet page in
            Chrome’s front window twice, {MEET_NAMES_PAUSE_SECONDS} seconds
            apart, including chat and captions if they are showing. It tells you
            only whether that name was there, whether anything changed, and how
            long it took. Nothing is read unless you press Check. It needs the
            macOS Accessibility permission and is not available during a live
            session.
          </p>
        </details>
        <p className="visually-hidden" role="status" data-meet-names-status>
          {announcement}
        </p>
        {busy && (
          <p className="small muted" data-meet-names-step>
            {phase ? PHASE[phase] : 'Starting…'}
          </p>
        )}
        {error && (
          <p role="alert" className="setting-error">
            {error}
          </p>
        )}
        {refusal && refusal !== 'permissionNeeded' && (
          <p data-meet-names-outcome={refusal}>{REFUSED[refusal]}</p>
        )}
        {refusal === 'permissionNeeded' && (
          <div
            className="meet-names-permission"
            role="group"
            aria-labelledby="meet-names-permission-heading"
            data-meet-names-outcome="permissionNeeded"
          >
            <h4 id="meet-names-permission-heading">{PERMISSION_HEADING}</h4>
            <p>
              Nothing was read. With this permission, macOS lets TalkQTE read
              what other apps show in their windows. TalkQTE uses it only when
              you press Check and only on Chrome’s front window. It reads the
              page’s text only when that window shows Google Meet
              (meet.google.com). What it reads stays on this Mac and is not
              saved, sent or logged.
            </p>
            <p>
              macOS words its request as letting TalkQTE “control this
              computer”. TalkQTE only reads: it never clicks or types in another
              app. Reading does make Chrome prepare this information, which can
              make Chrome use more memory and run slower for a while. You can
              turn the permission off again in System Settings → Privacy &amp;
              Security → Accessibility.
            </p>
            {askedBefore && access === null && <p>{STILL_NO_ACCESS}</p>}
            <button
              type="button"
              className="secondary-button"
              disabled={asking}
              onClick={() => void ask()}
            >
              Ask macOS for access
            </button>
            {access === 'asked' && <p>{ASKED}</p>}
            {access === 'granted' && <p>{ALLOWED}</p>}
            {access === 'unavailable' && <p>{REFUSED.unavailable}</p>}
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
                {guess}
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
              !e.repeat &&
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
            onClick={(event) => {
              // A key press reports no click count.
              if (!event.detail && performance.now() < keysQuietUntil.current)
                return;
              void cancelMeetNamesCheck().catch(() => {});
            }}
          >
            Stop check
          </button>
        ) : (
          <button
            type="button"
            className="secondary-button"
            onClick={(event) => {
              dropSecondPress(event.nativeEvent);
              keysQuietUntil.current = performance.now() + SETTLE_MS;
              void run();
            }}
          >
            Check
          </button>
        )}
      </div>
    </section>
  );
}
