import { useEffect, useState } from 'react';
import { invoke } from '@tauri-apps/api/core';
import { listen } from '@tauri-apps/api/event';
import { desktop } from '../lib/bridge';
import { platformName, usePlatform } from '../lib/platform';

interface Settings {
  enabled: boolean;
  autoStart: boolean;
  notFor: string[];
}

/** Settings: offer to start or auto-start a session when a call begins.
 * Offer in the dock is on by default on macOS (off in lab runs);
 * Start automatically is off until the person turns it on; saved in the
 * settings file. */
export function CallPromptSetting({
  transcription,
  cueProvider,
}: {
  /** The configured transcription service, when one is selected. */
  transcription?: string;
  /** The configured cue service, when one is selected. */
  cueProvider?: string | null;
} = {}) {
  const [settings, setSettings] = useState<Settings | null>(null);
  const [error, setError] = useState('');
  const platform = usePlatform();

  useEffect(() => {
    let alive = true;
    invoke<Settings>('call_prompt_settings')
      .then((next) => alive && setSettings(next))
      .catch(() => alive && setError('This setting is unavailable.'));
    // The menu bar has the same switch.
    let stop: (() => void) | undefined;
    if (desktop)
      void listen<Settings>('call-prompt:settings', ({ payload }) => {
        if (alive) setSettings(payload);
      })
        .then((unlisten) => {
          if (alive) stop = unlisten;
          else unlisten();
        })
        .catch(() => {});
    return () => {
      alive = false;
      stop?.();
    };
  }, []);

  async function change(command: string, args?: Record<string, unknown>) {
    setError('');
    try {
      setSettings(await invoke<Settings>(command, args));
    } catch (failure) {
      setError(
        typeof failure === 'string' && failure
          ? failure
          : 'The change was not confirmed. Try again.',
      );
    }
  }

  // The browser preview has no microphone or applications to notice.
  if (!desktop) return null;
  if (platform && !platform.callPrompt)
    return (
      <section className="setting" aria-labelledby="call-prompt-setting">
        <div>
          <h3 className="setting-heading" id="call-prompt-setting">
            When a call starts
          </h3>
          <p>
            Not available on {platformName(platform)} yet. On a Mac, TalkQTE can
            offer or start a live session when another app starts using the
            microphone; here, start a live session from the notebook.
          </p>
        </div>
      </section>
    );
  return (
    <section className="setting" aria-labelledby="call-prompt-setting">
      <div>
        <h3 className="setting-heading" id="call-prompt-setting">
          When a call starts
        </h3>
        {settings && (
          <>
            <label className="processing-option setting-option">
              <input
                type="checkbox"
                checked={settings.enabled}
                aria-describedby="call-prompt-offer-help"
                onChange={(event) =>
                  void change('set_call_prompt', {
                    enabled: event.target.checked,
                  })
                }
              />
              <span>Offer in the companion when a call seems to start</span>
            </label>
            <p id="call-prompt-offer-help" className="small muted">
              On by default. The offer shows a Start button; nothing is captured
              until you press it.
            </p>
            <label className="processing-option setting-option">
              <input
                type="checkbox"
                checked={settings.autoStart}
                aria-describedby="call-prompt-auto-help"
                onChange={(event) =>
                  void change('set_call_prompt', {
                    autoStart: event.target.checked,
                  })
                }
              />
              <span>Start automatically when a call begins</span>
            </label>
            <p id="call-prompt-auto-help" className="small muted">
              Off by default. When a known call app or browser uses your
              microphone, TalkQTE starts listening and sends your mic and macOS
              system audio to {transcription ?? 'your transcription service'}{' '}
              and recent lines to {cueProvider ?? 'your cue service'} until the
              call ends or you stop the session in the notebook or the menu bar.
            </p>
          </>
        )}
        <details className="settings-more">
          <summary>More about call detection</summary>
          <p>
            While TalkQTE is open, it notices when another app starts using your
            microphone or camera. It reads only which app is using them (its
            bundle identifier), never audio, video, or what is on screen, and
            that stays on this Mac. A camera-only preview screen never starts a
            session. While starting automatically, the companion shows Listening
            · Stop. During a live session, TalkQTE also offers a Call ended
            prompt if your call’s camera and microphone go inactive. Choosing
            Not for an app saves only its bundle identifier. You can also turn
            the offer off from the offer itself.
          </p>
        </details>
        {!!settings?.notFor.length && (
          <p className="small muted call-prompt-not-for">
            <span>Not offered for: {settings.notFor.join(', ')}.</span>
            <button
              className="secondary-button"
              onClick={() => void change('clear_call_prompt_apps')}
            >
              Offer for these again
            </button>
          </p>
        )}
        {error && (
          <p role="alert" className="call-prompt-setting-error">
            {error}
          </p>
        )}
      </div>
    </section>
  );
}
