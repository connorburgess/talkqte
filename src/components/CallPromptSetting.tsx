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
              On by default. The offer itself captures nothing. Choose Start to
              begin a session.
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
              Off by default. When a known call app or browser uses your mic,
              TalkQTE can start without asking. It sends your mic and macOS
              system audio (all apps except TalkQTE) to{' '}
              {transcription ?? 'your transcription service'} for transcription.
              It sends transcript lines, cues, the live list if enabled and any
              session name to {cueProvider ?? 'your cue service'}.<br />
              TalkQTE can miss the end of a call and keep sending data. Choose
              Stop live session in the notebook or Stop session… in the menu
              bar, then confirm in the notebook.
            </p>
          </>
        )}
        <details className="settings-more">
          <summary>More about call detection</summary>
          <p>
            With either setting on or during a live session, TalkQTE checks mic
            and camera activity, which app is in front and which apps macOS
            identifies as using the mic. Detection stays on this Mac and reads
            no audio, video or screen content. A camera alone never starts a
            session. Choosing Not for an app saves only its bundle identifier.
            You can turn off offers from the offer itself.
          </p>
          <p>
            After an automatic start, the companion bar shows Live and has no
            Stop button. Even with both settings off, a session can stop
            automatically. “Call ended” can appear after 12 seconds without
            camera or other-app mic activity. Its timer lasts 45 seconds. “No
            final transcript lines” can appear after 10 minutes without a final
            line from either source. Its timer lasts 5 minutes, even if
            transcription has stalled. Stop & save or an unanswered prompt can
            request a local save even with Ask each time or Don’t save. Keep
            recording dismisses the prompt. Timers run even when the companion
            is hidden.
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
