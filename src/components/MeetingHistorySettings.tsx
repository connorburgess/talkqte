import { useEffect, useId, useRef, useState } from 'react';
import {
  AFTER_SESSION_HELP,
  DELETE_WHILE_LIVE,
  deleteAllKeptMeetings,
  failure,
  historyStatus,
  keptMeetings,
  setAfterSessionKeep,
  setAutoPriorContext,
  type AfterSessionKeep,
  type HistoryStatus,
} from '../lib/meetingHistory';
import { dropSecondPress } from '../lib/secondPress';
import './meeting-history.css';
import {
  notMacos,
  thisDevice,
  usePlatform,
  type PlatformCapabilities,
} from '../lib/platform';

/** Tauri's app data folder for `com.talkqte.desktop`, for a build whose
 * status does not say where (older than `folder`). */
function defaultFolder(platform: PlatformCapabilities | null) {
  switch (platform?.os) {
    case 'windows':
      return '%APPDATA%\\com.talkqte.desktop\\meetings';
    case 'linux':
    case 'other':
      return '~/.local/share/com.talkqte.desktop/meetings';
    default:
      return '~/Library/Application Support/com.talkqte.desktop/meetings';
  }
}

/** Settings → Kept meetings: whether ended meetings are kept automatically,
 * asked about, or left unsaved; where kept meetings live; and Delete all
 * meetings with an inline confirmation. */
export function MeetingHistorySettings({
  onDeleted,
  warnFollowUp,
  deletionWaits = false,
}: {
  onDeleted?: () => void;
  warnFollowUp?: boolean;
  /** A live session is open, so Delete all meetings waits for Stop. */
  deletionWaits?: boolean;
}) {
  const id = useId();
  const platform = usePlatform();
  const [status, setStatus] = useState<HistoryStatus | null>(null);
  const [unread, setUnread] = useState(false);
  /** Null when the saved meetings could not be counted. */
  const [count, setCount] = useState<number | null>(0);
  const [confirming, setConfirming] = useState(false);
  const [busy, setBusy] = useState(false);
  const [error, setError] = useState('');
  const [notice, setNotice] = useState('');
  // Keyboard focus follows the question: the safe choice when it opens, back
  // to Delete all meetings… when it is kept, and to the heading once there is
  // nothing left to delete.
  const headingRef = useRef<HTMLHeadingElement>(null);
  const cancelRef = useRef<HTMLButtonElement>(null);
  const askRef = useRef<HTMLButtonElement>(null);
  const focusAfter = useRef<typeof askRef | typeof headingRef | null>(null);
  useEffect(() => {
    focusAfter.current?.current?.focus();
    focusAfter.current = null;
  }, [confirming]);
  const ask = (event: { nativeEvent: Event }) => {
    dropSecondPress(event.nativeEvent);
    setNotice('');
    focusAfter.current = cancelRef;
    setConfirming(true);
  };

  const refresh = async () => {
    const [next, listing] = await Promise.all([
      historyStatus(),
      keptMeetings().catch(() => null),
    ]);
    setStatus(next);
    setUnread(false);
    setCount(listing && listing.meetings.length + listing.unreadable);
  };

  useEffect(() => {
    refresh().catch(() => setUnread(true));
  }, []);

  if (!status)
    return unread ? (
      <section className="setting" aria-labelledby={`${id}-title`}>
        <div className="history-settings">
          <h3 className="setting-heading" id={`${id}-title`}>
            Meetings
          </h3>
          <p className="history-help">
            TalkQTE could not read how meetings are saved, so it can’t be
            changed just now. Leave Settings and open it again to retry.
          </p>
        </div>
      </section>
    ) : null;
  const mac = !notMacos(platform);
  const off =
    status.availability === 'labRun' || status.availability === 'unavailable';

  return (
    <section className="setting" aria-labelledby={`${id}-title`}>
      <div className="history-settings">
        <h3
          ref={headingRef}
          className="setting-heading"
          id={`${id}-title`}
          tabIndex={-1}
        >
          Meetings
        </h3>
        {status.availability === 'labRun' && (
          <p className="history-help">Lab runs don’t read or save meetings.</p>
        )}
        {status.availability === 'unavailable' && (
          <p className="history-help">
            Meetings are not available in this launch.
          </p>
        )}
        {status.availability === 'newer' && (
          <p className="history-help">
            Your meetings were saved by a newer version of TalkQTE and are left
            as they are. Delete all meetings still removes them.
          </p>
        )}
        {!off && (
          <>
            <div className="setting-control">
              <label htmlFor={`${id}-after-keep`}>
                After a live session ends
              </label>
              <select
                id={`${id}-after-keep`}
                value={status.afterSessionKeep}
                disabled={busy}
                aria-describedby={`${id}-offer`}
                onChange={(event) => {
                  const mode = event.target.value as AfterSessionKeep;
                  setBusy(true);
                  setError('');
                  setAfterSessionKeep(mode)
                    .then(refresh)
                    .catch((problem) =>
                      setError(
                        failure(problem, 'The setting was not changed.'),
                      ),
                    )
                    .finally(() => setBusy(false));
                }}
              >
                <option value="auto">Save automatically (default)</option>
                <option value="ask">Ask each time</option>
                <option value="off">Don’t save</option>
              </select>
            </div>
            {/* The one line that changes with the choice, so it is also what
                announces the change. */}
            <p className="history-help" id={`${id}-offer`} role="status">
              {AFTER_SESSION_HELP[status.afterSessionKeep]}
            </p>
            <label className="processing-option">
              <input
                type="checkbox"
                checked={status.autoPriorContext}
                disabled={busy}
                aria-describedby={`${id}-auto-prior`}
                onChange={(event) => {
                  const enabled = event.target.checked;
                  setBusy(true);
                  setError('');
                  setAutoPriorContext(enabled)
                    .then(refresh)
                    .catch((problem) =>
                      setError(
                        failure(problem, 'The setting was not changed.'),
                      ),
                    )
                    .finally(() => setBusy(false));
                }}
              />
              <span>Auto-select relevant past meetings as prior context</span>
            </label>
            <p className="history-help" id={`${id}-auto-prior`}>
              Up to 3 meetings that match your Focus and title, or else the
              newest. Notes only, never transcripts or archived meetings, and
              nothing is sent until you approve it.
            </p>
            <details className="settings-more">
              <summary>What is saved and where</summary>
              <p className="history-help">
                Saves title, date, length, sources, transcript, notes, cues, and
                kept meeting notes, never keys. Text from the meeting window is
                saved too if Read the meeting window is on. Audio is saved only
                when Keep a local audio recording of each session is on
                (Settings, Capture &amp; prompts), and then only on{' '}
                {thisDevice(platform)}. Saved meetings are not encrypted by
                TalkQTE, and{' '}
                {mac ? 'backups such as Time Machine' : 'system backups'} may
                keep copies after you delete them. If a save fails, an
                unencrypted recovery copy waits, whichever option is set above,
                until you save or discard it.
              </p>
              <p className="history-help">
                Stored unencrypted in{' '}
                <code>{status.folder ?? defaultFolder(platform)}</code>,
                readable only by your account
                {mac ? ' (FileVault encrypts the disk)' : ''}. The call app’s
                name is not saved.
              </p>
            </details>
            {!confirming && (
              <div className="history-actions">
                <button
                  ref={askRef}
                  className="secondary-button history-danger"
                  disabled={busy || count === 0 || deletionWaits}
                  aria-describedby={`${id}-count`}
                  onClick={ask}
                >
                  Delete all meetings…
                </button>
                <span className="history-help" id={`${id}-count`}>
                  {count === 0
                    ? 'No saved meetings.'
                    : deletionWaits
                      ? DELETE_WHILE_LIVE
                      : count === null
                        ? 'Your saved meetings could not be counted just now.'
                        : count === 1
                          ? '1 saved meeting.'
                          : `${count} saved meetings.`}
                </span>
              </div>
            )}
          </>
        )}
        {status.availability === 'newer' && !confirming && (
          <div className="history-actions">
            <button
              ref={askRef}
              className="secondary-button history-danger"
              disabled={busy || deletionWaits}
              aria-describedby={deletionWaits ? `${id}-count` : undefined}
              onClick={ask}
            >
              Delete all meetings…
            </button>
            {deletionWaits && (
              <span className="history-help" id={`${id}-count`}>
                {DELETE_WHILE_LIVE}
              </span>
            )}
          </div>
        )}
        {confirming && (
          <div
            className="history-confirm"
            role="group"
            aria-labelledby={`${id}-confirm`}
          >
            <p id={`${id}-confirm`}>
              Delete all saved meetings from {thisDevice(platform)}? Notes
              prepared for calendar meetings go too. This cannot be undone.
              Export any you want to keep first.
              {warnFollowUp &&
                ' This also clears your uncopied follow-up edits.'}
            </p>
            {deletionWaits && (
              <p className="history-help">{DELETE_WHILE_LIVE}</p>
            )}
            <div className="history-actions">
              <button
                className="secondary-button history-danger"
                disabled={busy || deletionWaits}
                onClick={(event) => {
                  dropSecondPress(event.nativeEvent);
                  setBusy(true);
                  setError('');
                  deleteAllKeptMeetings()
                    .then(() => {
                      focusAfter.current = headingRef;
                      setConfirming(false);
                      setNotice('All saved meetings deleted.');
                      onDeleted?.();
                      return refresh();
                    })
                    .catch((problem) =>
                      setError(
                        failure(problem, 'The meetings could not be deleted.'),
                      ),
                    )
                    .finally(() => setBusy(false));
                }}
              >
                Delete all meetings
              </button>
              <button
                ref={cancelRef}
                className="secondary-button"
                disabled={busy}
                onClick={(event) => {
                  dropSecondPress(event.nativeEvent);
                  focusAfter.current = askRef;
                  setConfirming(false);
                }}
              >
                Cancel
              </button>
            </div>
          </div>
        )}
        {notice && <p role="status">{notice}</p>}
        {error && <p role="alert">{error}</p>}
      </div>
    </section>
  );
}
