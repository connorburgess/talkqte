import { useEffect, useRef, useState } from 'react';
import { desktop } from '../lib/bridge';
import { thisDevice, usePlatform } from '../lib/platform';
import { dropSecondPress } from '../lib/secondPress';
import {
  resetSettings,
  SETTINGS_UNREAD,
  settingsStatus,
  type SettingsStatus,
} from '../lib/savedSettings';

function message(failure: unknown, fallback: string) {
  return typeof failure === 'string' && failure ? failure : fallback;
}

/** Settings: what TalkQTE remembers between launches, and Reset settings.
 * `onReset` runs after the file is gone, so the page can show defaults. */
export function SavedSettings({ onReset }: { onReset: () => void }) {
  const [status, setStatus] = useState<SettingsStatus | null>(null);
  const [confirming, setConfirming] = useState(false);
  const [resetting, setResetting] = useState(false);
  const [error, setError] = useState('');
  const [notice, setNotice] = useState('');
  const platform = usePlatform();
  const keepRef = useRef<HTMLButtonElement>(null);
  const askRef = useRef<HTMLButtonElement>(null);
  // Keyboard focus follows the question: the safe choice when it opens, and
  // back to Reset settings… when it closes.
  const focusAfter = useRef<'keep' | 'ask' | null>(null);
  useEffect(() => {
    const target = focusAfter.current;
    focusAfter.current = null;
    if (target === 'keep') keepRef.current?.focus();
    else if (target === 'ask') askRef.current?.focus();
  }, [confirming]);

  useEffect(() => {
    let alive = true;
    void settingsStatus().then((next) => alive && setStatus(next));
    return () => {
      alive = false;
    };
  }, []);

  // The browser preview keeps nothing between visits.
  if (!desktop) return null;
  const labRun = status?.saving === 'labRun';
  return (
    <section className="setting" aria-labelledby="saved-settings">
      <div>
        <h3 className="setting-heading" id="saved-settings" tabIndex={-1}>
          Saved settings
        </h3>
        <p>
          Preferences on this page are saved between launches{' '}
          {platform?.os === 'windows'
            ? 'in your user app data folder. Keys stay in Windows Credential Manager, and nothing from a meeting is saved there.'
            : platform?.os === 'linux'
              ? 'in your home folder, readable only by you. Keys stay in your desktop keyring, and nothing from a meeting is saved there.'
              : 'on this Mac, readable only by you. Keys stay in your Keychain, and nothing from a meeting is saved there.'}
        </p>
        {labRun && (
          <p className="small muted" role="status">
            This is a lab run: its choices are not saved, and your settings file
            is not read.
          </p>
        )}
        {status?.saving === 'unavailable' && (
          <p className="small muted" role="status">
            Settings cannot be saved on {thisDevice(platform)}, so they last
            until you quit.
          </p>
        )}
        {status?.saving === 'newer' && (
          <p className="small muted" role="status">
            Your settings were saved by a newer version of TalkQTE. This version
            uses its defaults and leaves them as they are; Reset settings
            deletes them so this version can save yours.
          </p>
        )}
        {status?.unread && (
          <p className="small muted" role="status">
            {SETTINGS_UNREAD[status.unread]} Saving a change keeps a copy of the
            old file beside the new one. Reset settings deletes both.
          </p>
        )}
        {status?.error && (
          <p className="setting-error" role="alert">
            {status.error}
          </p>
        )}
        {error && (
          <p className="setting-error" role="alert">
            {error}
          </p>
        )}
        <p className="visually-hidden" role="status">
          {notice}
        </p>
      </div>
      {confirming ? (
        <div className="setting-control">
          <p id="reset-settings-question">
            Return every setting to its default? Notes prepared for calendar
            meetings and your answers about repeating meetings are cleared too.
          </p>
          <button
            type="button"
            className="secondary-button"
            aria-describedby="reset-settings-question"
            disabled={resetting}
            onClick={(event) => {
              dropSecondPress(event.nativeEvent);
              setError('');
              setResetting(true);
              void resetSettings().then(
                () => {
                  setResetting(false);
                  focusAfter.current = 'ask';
                  setConfirming(false);
                  setNotice('Settings are back to their defaults.');
                  onReset();
                  void settingsStatus().then(setStatus);
                },
                (failure) => {
                  setResetting(false);
                  setError(message(failure, 'Settings were not reset.'));
                },
              );
            }}
          >
            Reset settings
          </button>
          <button
            ref={keepRef}
            type="button"
            className="secondary-button"
            disabled={resetting}
            onClick={(event) => {
              dropSecondPress(event.nativeEvent);
              focusAfter.current = 'ask';
              setConfirming(false);
            }}
          >
            Keep them
          </button>
        </div>
      ) : (
        <button
          ref={askRef}
          type="button"
          className="secondary-button"
          disabled={labRun}
          onClick={(event) => {
            dropSecondPress(event.nativeEvent);
            setNotice('');
            focusAfter.current = 'keep';
            setConfirming(true);
          }}
        >
          Reset settings…
        </button>
      )}
    </section>
  );
}
