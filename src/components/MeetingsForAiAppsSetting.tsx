import { useEffect, useId, useRef, useState } from 'react';
import { copyBlocked, copyMarkdownToClipboard } from '../lib/copyMarkdown';
import { failure, keptMeetings } from '../lib/meetingHistory';
import {
  AI_APPS_CAN_READ,
  AI_APPS_FIXED_REASON,
  AI_APPS_MEANS,
  mcpEntry,
  setMeetingsForAiApps,
  sharedCount,
  useMeetingsForAiApps,
} from '../lib/meetingsForAiApps';
import { SETTLE_MS, dropHeldPresses } from '../lib/secondPress';
import './meeting-history.css';

function countText(on: boolean, shared: number | null) {
  if (shared === null)
    return on
      ? 'TalkQTE could not count the shared meetings just now. Each shared meeting says so in Meetings.'
      : '';
  const meetings = shared === 1 ? '1 meeting is' : `${shared} meetings are`;
  if (on)
    return shared === 0
      ? `No meetings are shared yet. To share one, open it in Meetings and tick “${AI_APPS_CAN_READ}”.`
      : `${meetings} shared. Each says so in Meetings; open one to stop sharing it.`;
  return shared === 0
    ? ''
    : `${meetings} already marked to share from before. Turning this on shares ${shared === 1 ? 'it' : 'them'} again.`;
}

/** Settings → Meetings: the one switch for letting AI apps on this computer
 * read the kept meetings a person shares, and, while it is on, the entry to
 * add to an AI app. The switch shows what the settings file holds: it moves
 * only when Rust answers, and a choice that was not saved is said. */
export function MeetingsForAiAppsSetting({
  reread,
  onOpenMeetings,
}: {
  /** Changes when kept meetings changed, so the count is read again. */
  reread?: unknown;
  onOpenMeetings?: () => void;
}) {
  const id = useId();
  const status = useMeetingsForAiApps(reread);
  const [shared, setShared] = useState<number | null>(null);
  const [busy, setBusy] = useState(false);
  const [error, setError] = useState('');
  const [copied, setCopied] = useState('');
  const started = useRef(false);
  /** Until when a press is taken for the one before it. */
  const quietUntil = useRef(0);
  const entry = useRef<HTMLTextAreaElement>(null);
  const on = status?.on;

  useEffect(() => {
    let stale = false;
    keptMeetings()
      .then((listing) => {
        if (!stale)
          setShared(
            listing.availability === 'on'
              ? sharedCount(listing.meetings)
              : null,
          );
      })
      .catch(() => {
        if (!stale) setShared(null);
      });
    return () => {
      stale = true;
    };
  }, [reread, on]);

  useEffect(() => {
    if (!on) setCopied('');
  }, [on]);

  if (!status) return null;

  const change = async (next: boolean) => {
    // One press, one change: a second tap or key press that lands while the
    // first is being saved, or just after it, is the same press.
    if (started.current || performance.now() < quietUntil.current) return;
    started.current = true;
    setBusy(true);
    setError('');
    try {
      await setMeetingsForAiApps(next);
    } catch (problem) {
      setError(
        failure(problem, 'That could not be saved, so nothing changed.'),
      );
    } finally {
      started.current = false;
      quietUntil.current = performance.now() + SETTLE_MS;
      setBusy(false);
    }
  };

  const text = status.executable ? mcpEntry(status.executable) : '';
  // Nothing is counted for a switch that may be on or off.
  const count = status.fixed === 'unread' ? '' : countText(status.on, shared);

  return (
    <section
      className="setting"
      aria-labelledby={`${id}-title`}
      onKeyDown={dropHeldPresses}
    >
      <div className="history-settings ai-apps-setting">
        <h3 className="setting-heading" id={`${id}-title`}>
          AI apps
        </h3>
        <label className="processing-option">
          <input
            type="checkbox"
            role="switch"
            checked={status.on}
            // Not `disabled` while saving: the focus would be lost. `change`
            // drops a press that comes then.
            disabled={!status.canChange}
            aria-busy={busy || undefined}
            aria-describedby={`${id}-help${status.fixed ? ` ${id}-fixed` : ''}`}
            onChange={(event) => void change(event.target.checked)}
          />
          <span>Let AI apps on this computer read meetings you share</span>
        </label>
        {status.fixed && (
          <p className="history-help" id={`${id}-fixed`}>
            {AI_APPS_FIXED_REASON[status.fixed]}
          </p>
        )}
        {/* Under the switch it belongs to. Not a paragraph: a paragraph right
            after the label is drawn as the label's help. */}
        {error && <div role="alert">{error}</div>}
        <div className="ai-apps-terms" id={`${id}-help`}>
          <p className="history-help">
            {
              AI_APPS_MEANS[
                status.on ? 'on' : status.fixed === 'unread' ? 'unread' : 'off'
              ]
            }
          </p>
          <ul className="history-help">
            <li>
              Sharing is with every AI app or other program on this computer
              that is given{' '}
              {status.on
                ? 'the entry below'
                : 'TalkQTE’s entry, shown here once this is on'}
              , not with one app you choose.
            </li>
            <li>
              An AI app may send what it reads to its own AI provider, under
              your own account there.
            </li>
            <li>What was read cannot be taken back.</li>
            <li>
              Turning this off stops AI apps reading from their next request on.
            </li>
          </ul>
        </div>
        {/* Always there, so that a screen reader is told when it changes. */}
        <p className="history-help" role="status">
          {count}
        </p>
        {status.on && onOpenMeetings && (
          <div className="history-actions">
            <button
              type="button"
              className="secondary-button"
              onClick={onOpenMeetings}
            >
              Choose in Meetings
            </button>
          </div>
        )}
        {status.on && (
          <div
            className="ai-apps-connect"
            role="group"
            aria-labelledby={`${id}-connect`}
          >
            <h4 className="setting-heading" id={`${id}-connect`}>
              Connect an AI app
            </h4>
            {text ? (
              <>
                <p className="history-help" id={`${id}-entry-help`}>
                  Add this entry yourself to the AI app’s list of MCP servers,
                  the programs it may connect to. TalkQTE changes no other app’s
                  settings. If the app asks for a command and its arguments
                  instead, the command is the path below and the one argument is{' '}
                  <code>mcp</code>.
                </p>
                <textarea
                  ref={entry}
                  className="ai-apps-entry"
                  readOnly
                  rows={10}
                  spellCheck={false}
                  aria-label="Entry for an AI app’s MCP settings"
                  aria-describedby={`${id}-entry-help`}
                  value={text}
                />
                <div className="history-actions">
                  <button
                    type="button"
                    className="secondary-button"
                    onClick={() => {
                      void copyMarkdownToClipboard(text, entry.current).then(
                        (result) =>
                          setCopied(
                            result.startsWith('Copied')
                              ? 'Copied.'
                              : copyBlocked('The entry'),
                          ),
                      );
                    }}
                  >
                    Copy entry
                  </button>
                  <span className="history-help" role="status">
                    {copied}
                  </span>
                </div>
              </>
            ) : (
              <p className="history-help">
                TalkQTE could not find where it is installed on this computer,
                so there is no entry to copy. An AI app starts the TalkQTE
                program itself with the one argument <code>mcp</code>.
              </p>
            )}
          </div>
        )}
      </div>
    </section>
  );
}
