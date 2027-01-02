import { useEffect, useRef, useState } from 'react';
import { isKeysStatus, ProviderKeysRows } from './ProviderKeys';
import {
  cueProviderName,
  keyStoreLabel,
  keysStatus,
  providerPreferences,
  transcriptionProvider,
  transcriptionProviderName,
  watchKeys,
  watchPreviewPreferences,
  type CueProvider,
  type KeysStatus,
  type TranscriptionProvider,
} from '../lib/providerKeys';
import { step2MissingKeysNote, step4NotReadyReason } from '../lib/onboarding';
import {
  deviceName,
  notMacos,
  platformName,
  usePlatform,
  type PlatformCapabilities,
} from '../lib/platform';
import { keepFocus } from '../lib/keepFocus';
import { dropHeldPresses, dropSecondPress } from '../lib/secondPress';
import './onboarding.css';

type Step = 1 | 2 | 3 | 4;

interface OnboardingProps {
  canStartLive: boolean;
  onSkip: () => void;
  onFinish: () => void;
  onStartLive: () => void;
  onKeysChanged?: () => void;
  /** The configured transcription service, once a key is set. */
  transcription?: string;
  /** The configured cue service, once a key is set. */
  cueProvider?: string | null;
  /** Why a live session cannot start yet (usually a missing key), or null
   * when it can. */
  liveUnavailableReason?: string | null;
}

const STEP_META: Record<
  Step,
  { badge: string; badgeClass?: string; heading: string; nextLabel?: string }
> = {
  1: {
    badge: 'Alpha · macOS',
    heading: 'One quiet cue beside your live call',
    nextLabel: 'Next: Your keys',
  },
  2: {
    badge: 'Stored in macOS Keychain',
    heading: 'Connect your service keys',
    nextLabel: 'Next: Permissions',
  },
  3: {
    badge: 'Nothing requested here',
    heading: 'What macOS will ask later',
    nextLabel: 'Next: First session',
  },
  4: {
    badge: 'Ready to start',
    badgeClass: 'is-set',
    heading: 'How a live session starts and stops',
  },
};

export function Onboarding({
  canStartLive,
  onSkip,
  onFinish,
  onStartLive,
  onKeysChanged,
  transcription,
  cueProvider,
  liveUnavailableReason,
}: OnboardingProps) {
  const [step, setStep] = useState<Step>(1);
  const [keys, setKeys] = useState<KeysStatus>();
  const [selectedStt, setSelectedStt] =
    useState<TranscriptionProvider>('deepgram');
  const [selectedCue, setSelectedCue] = useState<CueProvider>('anthropic');
  const keyStore = keys?.store;
  const platform = usePlatform();
  const other = notMacos(platform);
  const device = deviceName(platform);
  const [confirmSkip, setConfirmSkip] = useState(false);
  const headingRef = useRef<HTMLHeadingElement>(null);
  const dialogRef = useRef<HTMLDialogElement>(null);
  const keepButtonRef = useRef<HTMLButtonElement>(null);
  const confirmSkipButtonRef = useRef<HTMLButtonElement>(null);

  // Track key store, key states, and selected providers so Step 2 and Step 4
  // reflect the user's actual choices and name every missing key at once.
  useEffect(() => {
    let live = true;
    let stopWatchKeys: (() => void) | undefined;
    keysStatus().then(
      (status) => {
        if (live && isKeysStatus(status)) setKeys(status);
      },
      () => {},
    );
    watchKeys((next) => {
      if (live && isKeysStatus(next)) setKeys(next);
    }).then(
      (unlisten) => (live ? (stopWatchKeys = unlisten) : unlisten()),
      () => {},
    );
    transcriptionProvider().then(
      (provider) => {
        if (live && (provider === 'deepgram' || provider === 'elevenlabs')) {
          setSelectedStt(provider);
        }
      },
      () => {},
    );
    providerPreferences().then(
      (prefs) => {
        if (live && prefs?.cueProvider) setSelectedCue(prefs.cueProvider);
      },
      () => {},
    );
    const stopPreviewPrefs = watchPreviewPreferences((prefs) => {
      if (live) setSelectedCue(prefs.cueProvider);
    });
    return () => {
      live = false;
      stopWatchKeys?.();
      stopPreviewPrefs();
    };
  }, []);

  const selectedSttName = transcriptionProviderName(selectedStt);
  const selectedCueName = cueProviderName(selectedCue);
  const missingNote = step2MissingKeysNote(keys, selectedStt, selectedCue);
  const notReadyReason = step4NotReadyReason(
    liveUnavailableReason,
    keys,
    selectedStt,
    selectedCue,
  );
  const showMacKeychainNote =
    !other && keyStore?.kind === 'keychain' && keyStore.available;

  // Move keyboard and screen-reader focus to the step heading on mount and on
  // every step change.
  useEffect(() => {
    headingRef.current?.focus();
  }, [step]);

  // Escape anywhere during onboarding asks to confirm skipping setup.
  useEffect(() => {
    const onKeyDown = (event: KeyboardEvent) => {
      if (event.key !== 'Escape' || confirmSkip) return;
      event.preventDefault();
      setConfirmSkip(true);
    };
    window.addEventListener('keydown', onKeyDown);
    return () => window.removeEventListener('keydown', onKeyDown);
  }, [confirmSkip]);

  // Open/close the native modal dialog and keep focus inside it while open.
  useEffect(() => {
    const dialog = dialogRef.current;
    if (!dialog) return;
    if (confirmSkip) {
      if (!dialog.open) dialog.showModal();
      keepButtonRef.current?.focus();
    } else if (dialog.open) {
      dialog.close();
    }
  }, [confirmSkip]);

  const closeSkipDialog = () => {
    setConfirmSkip(false);
    headingRef.current?.focus();
  };

  const meta =
    step === 1 && other
      ? { ...STEP_META[1], badge: `Alpha · ${platformName(platform)}` }
      : step === 3 && other
        ? {
            ...STEP_META[3],
            heading: 'What TalkQTE will use later',
          }
        : step === 2
          ? {
              ...STEP_META[2],
              badge:
                keyStore && !keyStore.available
                  ? 'No keyring on this system'
                  : `Stored in ${keyStoreLabel(keyStore?.kind)}`,
            }
          : step === 4 && liveUnavailableReason
            ? { ...STEP_META[4], badge: 'Not ready', badgeClass: undefined }
            : STEP_META[step];

  return (
    <section
      ref={keepFocus}
      onKeyDown={dropHeldPresses}
      className="onboarding-flow"
      aria-labelledby="onboarding-step-heading"
    >
      <div className="ob-canvas">
        <header className="ob-head">
          <span className="ob-step-indicator">Step {step} of 4</span>
          {step === 2 ? (
            <span className="ob-head-note">{meta.badge}</span>
          ) : (
            <span
              className={`ob-chip${meta.badgeClass ? ` ${meta.badgeClass}` : ''}`}
            >
              {meta.badge}
            </span>
          )}
        </header>

        <div className="ob-body">
          {/* The page's one level-one heading while setup is shown. */}
          <h1
            id="onboarding-step-heading"
            ref={headingRef}
            tabIndex={-1}
            className="ob-h2"
          >
            {meta.heading}
          </h1>

          {step === 1 && (
            <>
              <p className="ob-lead">
                TalkQTE sits beside your meeting on {platformName(platform)} and
                surfaces one short, source-backed cue when a moment matters.
              </p>
              {other && platform && <PlatformLimits platform={platform} />}

              <div className="ob-cue-card" aria-label="Fictional example cue">
                <div className="ob-cue-top">
                  <span className="ob-cue-lead">
                    <span className="ob-cue-dot" aria-hidden="true" />
                    Context · Fictional example
                  </span>
                  <span className="ob-cue-x" aria-hidden="true">
                    ×
                  </span>
                </div>
                <p className="ob-cue-statement">
                  Earlier, legal said review takes two days.
                </p>
                <div className="ob-cue-track" aria-hidden="true">
                  <span className="ob-cue-fill" />
                </div>
                <div className="ob-cue-source">
                  <span className="ob-cue-source-label">
                    From the conversation (fictional)
                  </span>
                  <p className="ob-cue-source-quote">
                    “Legal told us review takes two days.”
                  </p>
                </div>
              </div>

              <div className="ob-ways">
                <span className="ob-ways-label">Two ways to use TalkQTE</span>
                <div className="ob-ways-grid">
                  <div className="ob-way is-active">
                    <div className="ob-card-head">
                      <strong>Free</strong>
                      <span className="ob-chip is-set">Alpha</span>
                    </div>
                    <p>
                      With your own keys: you pay your transcription and cue
                      providers directly, and audio and text go from {device} to
                      those providers.
                    </p>
                  </div>
                  <div className="ob-way is-disabled" aria-disabled="true">
                    <div className="ob-card-head">
                      <strong>Pro</strong>
                      <span className="ob-chip">Planned</span>
                    </div>
                    <p>
                      Pay as you go per meeting hour, with no keys. Not
                      available yet.
                    </p>
                  </div>
                </div>
              </div>
            </>
          )}

          {step === 2 && (
            <>
              <p className="ob-lead">
                A live session needs your {selectedSttName} (transcription) and{' '}
                {selectedCueName} (cues) keys, marked Selected below; other
                services can be chosen in Settings. Nothing is sent until you
                press Test key.
              </p>
              {missingNote && (
                <p className="ob-missing-keys" role="status">
                  {missingNote}
                </p>
              )}
              {showMacKeychainNote && (
                <p className="ob-key-note">
                  macOS may show a Keychain permission prompt when saving or
                  reading a key so TalkQTE can access the entry it stores.
                </p>
              )}
              <ProviderKeysRows
                showWhereToGet
                selectedTranscriptionProvider={selectedStt}
                selectedCueProvider={selectedCue}
                onKeysChanged={(next) => {
                  if (next) setKeys(next);
                  onKeysChanged?.();
                }}
              />
            </>
          )}

          {step === 3 && other && platform && (
            <OtherPlatformPermissions platform={platform} />
          )}

          {step === 3 && !other && (
            <>
              <p className="ob-lead">
                macOS asks when you save or read keys or start a first session,
                not here.
              </p>

              <div className="ob-perm-card">
                <div className="ob-card-head">
                  <h2>Microphone</h2>
                  <span className="ob-card-meta">
                    Asked on first session start
                  </span>
                </div>
                <p>For your voice, in a live session or microphone check.</p>
              </div>

              <div className="ob-perm-card">
                <div className="ob-card-head">
                  <h2>System Audio Recording Only</h2>
                  <span className="ob-card-meta">
                    Asked on first session start
                  </span>
                </div>
                <p>
                  For the other side of your call (all apps except TalkQTE), on
                  macOS 14.2 and later. Without it, sessions use your microphone
                  only.
                </p>
              </div>

              <div className="ob-perm-card">
                <div className="ob-card-head">
                  <h2>Keychain access</h2>
                  <span className="ob-card-meta">
                    May appear when saving or reading keys
                  </span>
                </div>
                <p>
                  macOS may ask to allow TalkQTE to save or read your API keys
                  in Keychain. Allow access so TalkQTE can use the keys you
                  saved.
                </p>
              </div>
            </>
          )}

          {step === 4 && (
            <>
              {notReadyReason && (
                <div className="ob-perm-card ob-start-blocked">
                  <h2>Not ready to start</h2>
                  <p role="status">{notReadyReason}</p>
                  <button
                    type="button"
                    className="secondary-button ob-foot-button ob-start-blocked-action"
                    onClick={() => setStep(2)}
                  >
                    Add keys in Step 2
                  </button>
                </div>
              )}
              <p className="ob-lead">
                Start sends audio to {transcription ?? selectedSttName} and
                recent lines to {cueProvider ?? selectedCueName}, until you
                stop.
              </p>

              <div className="ob-perm-card">
                <ol className="ob-sequence-list">
                  <li>
                    <strong>Start live session</strong> opens the floating
                    companion and starts capture on {device}.
                  </li>
                  <li>
                    <strong>Pause cues</strong> keeps listening.{' '}
                    <strong>Turn off cues</strong> stops sending lines;
                    transcription continues.
                  </li>
                  <li>
                    <strong>Stop live session</strong>, in the notebook,
                    releases{' '}
                    {platform?.os === 'windows'
                      ? 'the microphone and system audio capture'
                      : other
                        ? 'the microphone'
                        : 'the microphone and system audio tap'}{' '}
                    and stops sending.
                  </li>
                </ol>
                <details className="settings-more">
                  <summary>What is sent</summary>
                  <p>
                    For transcription, session audio, up to 480 minutes per
                    session. For cue decisions, up to six recent transcript
                    lines, the cue on screen and earlier cues, and your session
                    name if set; never audio, your notes or focus lines.
                  </p>
                </details>
              </div>
            </>
          )}
        </div>

        <footer className="ob-foot">
          <button
            type="button"
            className="secondary-button ob-foot-button"
            onClick={onSkip}
          >
            Skip setup
          </button>
          <div className="ob-foot-group">
            <button
              type="button"
              className="secondary-button ob-foot-button"
              disabled={step === 1}
              onClick={(event) => {
                dropSecondPress(event.nativeEvent);
                setStep((current) => (current - 1) as Step);
              }}
            >
              Back
            </button>
            {step < 4 ? (
              <button
                type="button"
                className="primary-button ob-foot-button"
                onClick={(event) => {
                  // On the last step, Start live session comes in its place.
                  dropSecondPress(event.nativeEvent);
                  setStep((current) => (current + 1) as Step);
                }}
              >
                {meta.nextLabel}
              </button>
            ) : (
              <>
                <button
                  type="button"
                  className="secondary-button ob-foot-button"
                  onClick={onFinish}
                >
                  Go to the notebook
                </button>
                <button
                  type="button"
                  className="primary-button ob-foot-button"
                  disabled={!canStartLive}
                  data-starts
                  onClick={(event) => {
                    dropSecondPress(event.nativeEvent);
                    onStartLive();
                  }}
                >
                  Start live session
                </button>
              </>
            )}
          </div>
        </footer>
      </div>

      <dialog
        ref={dialogRef}
        className="ob-skip-dialog"
        aria-labelledby="ob-skip-title"
        onCancel={(event) => {
          event.preventDefault();
          closeSkipDialog();
        }}
        onKeyDown={(event) => {
          if (event.key !== 'Tab') return;
          const first = keepButtonRef.current;
          const last = confirmSkipButtonRef.current;
          if (!first || !last) return;
          if (event.shiftKey && document.activeElement === first) {
            event.preventDefault();
            last.focus();
          } else if (!event.shiftKey && document.activeElement === last) {
            event.preventDefault();
            first.focus();
          }
        }}
      >
        <h2 id="ob-skip-title">Skip setup for now?</h2>
        <p>
          You can add your keys or run through these four steps again any time
          from Settings → Set up TalkQTE again.
        </p>
        <div className="ob-skip-actions">
          <button
            ref={keepButtonRef}
            type="button"
            className="secondary-button ob-foot-button"
            onClick={closeSkipDialog}
          >
            Keep setting up
          </button>
          <button
            ref={confirmSkipButtonRef}
            type="button"
            className="primary-button ob-foot-button"
            onClick={() => {
              setConfirmSkip(false);
              onSkip();
            }}
          >
            Skip setup
          </button>
        </div>
      </dialog>
    </section>
  );
}

/** Step 1 on Windows and Linux: what this build does not do yet, before the
 * person adds keys. */
function PlatformLimits({ platform }: { platform: PlatformCapabilities }) {
  const name = platformName(platform);
  return (
    <div className="ob-perm-card" aria-label={`What the ${name} build does`}>
      <div className="ob-card-head">
        <h2>The {name} test build</h2>
        <span className="ob-chip">Unsigned · not checked on hardware</span>
      </div>
      <p>
        {platform.os === 'windows'
          ? 'Live sessions here hear your microphone and system audio: every app except TalkQTE, including the one your call is in (Windows 10 version 2004 or later; older versions hear the microphone only).'
          : `Live sessions here hear your microphone only. Hearing another application, such as the app your call is in, is not available on ${name} yet; with headphones, the microphone hears your side of a call only.`}{' '}
        The offer to start when a call begins is macOS-only for now.{' '}
        {platform.os === 'windows'
          ? 'The companion stays on top of other windows but may not show over a full-screen meeting.'
          : 'On GNOME with Wayland, the companion opens in the middle of the screen, takes the keyboard focus when it appears and does not stay on top of other windows.'}{' '}
        This build has not yet been checked on a real{' '}
        {platform.os === 'windows' ? 'Windows PC' : 'Linux machine'}.
      </p>
    </div>
  );
}

/** Step 3 on Windows and Linux: there is no access prompt to expect. */
function OtherPlatformPermissions({
  platform,
}: {
  platform: PlatformCapabilities;
}) {
  const name = platformName(platform);
  return (
    <>
      <p className="ob-lead">
        {name} does not ask TalkQTE for microphone access with a prompt, and
        nothing is captured or requested on this screen.
      </p>
      <div className="ob-perm-card">
        <div className="ob-card-head">
          <h2>Microphone</h2>
          <span className="ob-card-meta">Used from session start</span>
        </div>
        <p>
          {platform.os === 'windows'
            ? 'TalkQTE uses your default input from Settings → System → Sound. If Settings → Privacy & security → Microphone does not let desktop apps use the microphone, a session cannot start until you turn that on.'
            : 'TalkQTE uses the default input from your sound settings, through ALSA (PipeWire or PulseAudio on a desktop). It is opened only when you start a live session or microphone check.'}
        </p>
      </div>
      {platform.os === 'windows' ? (
        <div className="ob-perm-card">
          <div className="ob-card-head">
            <h2>System audio</h2>
            <span className="ob-card-meta">Used from session start</span>
          </div>
          <p>
            Beside your microphone, a live session hears every app except
            TalkQTE, including the one your call is in. Windows does not ask
            before an app hears this, so starting a session is the only consent
            step; Stop live session releases it. Needs Windows 10 version 2004
            or later; on an older Windows, sessions hear your microphone only.
          </p>
        </div>
      ) : (
        <div className="ob-perm-card">
          <div className="ob-card-head">
            <h2>Application audio</h2>
            <span className="ob-chip">Not available on {name} yet</span>
          </div>
          <p>
            Hearing one application, instead of or beside your microphone, is
            not available on {name} yet. Live sessions on {name} use the
            microphone only.
          </p>
        </div>
      )}
    </>
  );
}
