import { useEffect, useState } from 'react';
import { invoke } from '@tauri-apps/api/core';
import { desktop } from '../lib/bridge';
import { notMacos, platformName, usePlatform } from '../lib/platform';

type LoginStatus = 'off' | 'on' | 'needsApproval' | 'unavailable';

interface Presence {
  menuBar: boolean;
  keepRunning: boolean;
  openAtLogin: LoginStatus;
  error?: string;
}

function message(failure: unknown, fallback: string) {
  return typeof failure === 'string' && failure ? failure : fallback;
}

/** Settings: keep running in the menu bar when the notebook is closed (on
 * by default, so call detection keeps working), and Open at login (off by
 * default). Open at login is what macOS says, read each time this section
 * opens. */
export function MenuBarSettings() {
  const [presence, setPresence] = useState<Presence | null>(null);
  const [unread, setUnread] = useState(false);
  const [error, setError] = useState('');
  const platform = usePlatform();

  useEffect(() => {
    let alive = true;
    invoke<Presence>('presence_settings')
      .then((next) => alive && setPresence(next))
      .catch(() => alive && setUnread(true));
    return () => {
      alive = false;
    };
  }, []);

  async function change(command: string, args?: Record<string, unknown>) {
    setError('');
    try {
      const next = await invoke<Presence>(command, args);
      setPresence(next);
      if (next.error) setError(next.error);
    } catch (failure) {
      setError(message(failure, 'The change was not confirmed. Try again.'));
    }
  }

  // The browser preview has no menu bar or login items; neither do other
  // platforms yet, which say so.
  if (desktop && notMacos(platform))
    return (
      <section className="setting" aria-labelledby="menu-bar-setting">
        <div>
          <h3 className="setting-heading" id="menu-bar-setting">
            Menu bar and login
          </h3>
          <p>
            Not available on {platformName(platform)} yet: TalkQTE has no{' '}
            {platform?.os === 'windows' ? 'notification-area' : 'tray'} icon
            here and does not open at login. Closing the notebook quits TalkQTE.
          </p>
        </div>
      </section>
    );
  if (desktop && platform && unread)
    return (
      <section className="setting" aria-labelledby="menu-bar-setting">
        <div>
          <h3 className="setting-heading" id="menu-bar-setting">
            Menu bar and login
          </h3>
          <p>
            TalkQTE could not read these settings, so each may be on or off and
            can’t be changed just now. Leave Settings and open it again to
            retry.
          </p>
        </div>
      </section>
    );
  if (!desktop || !presence?.menuBar) return null;
  const login = presence.openAtLogin;
  return (
    <section className="setting" aria-labelledby="menu-bar-setting">
      <div>
        <h3 className="setting-heading" id="menu-bar-setting">
          Menu bar and login
        </h3>
        <p>Shows session state; nothing starts from the menu bar by itself.</p>
        <label className="processing-option setting-option">
          <input
            type="checkbox"
            checked={presence.keepRunning}
            aria-describedby="keep-running-help"
            onChange={(event) =>
              void change('set_keep_running_in_menu_bar', {
                enabled: event.target.checked,
              })
            }
          />
          <span>Keep running in the menu bar when the notebook is closed</span>
        </label>
        <p id="keep-running-help" className="small muted">
          On by default: closing the notebook hides it so call detection keeps
          running. Quit from the menu bar. When off, closing the notebook quits
          TalkQTE.
        </p>
        <label className="processing-option setting-option">
          <input
            type="checkbox"
            checked={login === 'on' || login === 'needsApproval'}
            disabled={login === 'unavailable'}
            aria-describedby="open-at-login-help"
            onChange={(event) =>
              void change('set_open_at_login', {
                enabled: event.target.checked,
              })
            }
          />
          <span>Open at login</span>
        </label>
        <p id="open-at-login-help" className="small muted" role="status">
          {login === 'on' &&
            'TalkQTE opens when you log in to this Mac. You can also change this in System Settings → General → Login Items.'}
          {login === 'off' && 'Off by default. macOS keeps this setting.'}
          {login === 'needsApproval' &&
            'macOS needs your approval before TalkQTE opens at login: allow it in System Settings → General → Login Items.'}
          {login === 'unavailable' &&
            'macOS will not add this copy of TalkQTE to your login items. If TalkQTE is not in your Applications folder, move it there, open it from there and try again.'}
        </p>
        {login === 'needsApproval' && (
          <button
            type="button"
            className="secondary-button"
            onClick={() => {
              setError('');
              invoke('open_login_items').catch(() =>
                setError('Could not open System Settings.'),
              );
            }}
          >
            Open Login Items
          </button>
        )}
        {error && (
          <p role="alert" className="setting-error">
            {error}
          </p>
        )}
      </div>
    </section>
  );
}
