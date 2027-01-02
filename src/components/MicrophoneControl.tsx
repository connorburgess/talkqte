import type { ReactNode, Ref } from 'react';
import {
  MEETING_SAVE_GUIDANCE,
  type HistoryAvailability,
} from '../lib/meetingHistory';
import { cannotSave } from '../lib/cannotSave';
import { desktop } from '../lib/bridge';
import { thisDevice, usePlatform } from '../lib/platform';
import { dropSecondPress } from '../lib/secondPress';
import {
  heardStatus,
  stopReleases,
  type CloudTranscription,
  type SessionSources,
} from '../lib/transcription';
import {
  microphoneLabel,
  type Microphone,
  type MicrophoneSnapshot,
} from '../lib/microphone';

function MicrophoneInput({
  state,
  defaultDeviceName,
  inSettings = false,
  inline = false,
}: {
  state: MicrophoneSnapshot | null;
  defaultDeviceName?: string | null;
  inSettings?: boolean;
  /** Inside a unified disclosure, show input guidance flat without nested details. */
  inline?: boolean;
}) {
  const platform = usePlatform();
  const opened =
    !!state && ['starting', 'listening', 'stopping'].includes(state.status);
  const idleDefault =
    inSettings && !opened ? (
      <p>
        Input device:{' '}
        <bdi>{(desktop && defaultDeviceName) || 'System default'}</bdi>
      </p>
    ) : null;
  if (!desktop || !state) {
    return idleDefault ? (
      <div className="microphone-input">{idleDefault}</div>
    ) : null;
  }
  const guidance =
    platform?.os === 'windows' ? (
      <p>
        Stop the microphone or live session and wait for Off. After an error,
        wait until Start is available. Choose an input in Windows Settings →
        System → Sound → Input, then start again here. Each start uses the
        Windows default input; TalkQTE does not switch devices automatically.
      </p>
    ) : platform?.os === 'linux' ? (
      <p>
        Stop the microphone or live session and wait for Off. After an error,
        wait until Start is available. Choose an input in your desktop&apos;s
        sound settings, then start again here. Each start uses the default
        input; TalkQTE does not switch devices automatically.
      </p>
    ) : (
      <p>
        On macOS, stop the microphone or live session and wait for Off. After an
        error, wait until Start is available. Choose an input in macOS System
        Settings → Sound → Input, then start again here. Each start uses the
        macOS default input; TalkQTE does not switch devices automatically.
      </p>
    );
  return (
    <div className="microphone-input">
      {opened && (state.deviceName || state.status === 'listening') ? (
        <p>
          {state.status === 'stopping' ? 'Releasing input: ' : 'Input: '}
          <bdi>{state.deviceName || 'name unavailable'}</bdi>
        </p>
      ) : (
        idleDefault
      )}
      {inline ? (
        <div className="microphone-input-guidance">
          <strong>Change microphone:</strong> {guidance}
        </div>
      ) : (
        <details>
          <summary>Change microphone</summary>
          {guidance}
        </details>
      )}
    </div>
  );
}

export function MicrophoneControl({
  microphone,
  live = false,
  preparing = false,
  cancelling = false,
  compact = false,
  inSettings = false,
  unified = false,
  stopActionRef,
  action,
  processingConfigured = false,
  processingApproved = true,
  sourceMayBeCapturing = false,
  sourceSession = null,
  sources,
  transcription,
  recording = false,
  history = null,
}: {
  microphone: Microphone;
  live?: boolean;
  preparing?: boolean;
  cancelling?: boolean;
  /** Compact active-mic indicator shown outside Settings when mic check runs. */
  compact?: boolean;
  /** Full microphone check inside Settings. */
  inSettings?: boolean;
  /** Composed into the unified Notebook live session header. */
  unified?: boolean;
  stopActionRef?: Ref<HTMLButtonElement>;
  action?: ReactNode;
  processingConfigured?: boolean;
  processingApproved?: boolean;
  /** macOS builds: a selected application may still be captured. */
  sourceMayBeCapturing?: boolean;
  /** macOS builds: the application a live session was started
   * for alone, with no microphone. */
  sourceSession?: string | null;
  /** The live session's sources, named in the processing review's words. */
  sources?: SessionSources;
  /** Development builds that selected cloud transcription only. */
  transcription?: CloudTranscription;
  /** This session's audio is being recorded on this Mac. */
  recording?: boolean;
  /** Whether this session can be saved; null while unknown. */
  history?: HistoryAvailability | null;
}) {
  const platform = usePlatform();
  const { state, error, busy, active, start, stop } = microphone;
  // Every live session names its transcription service.
  const provider = transcription?.provider ?? 'the transcription service';
  if (live || preparing) {
    const kept = recording
      ? `TalkQTE keeps a recording of it on ${thisDevice(platform)} only.`
      : 'TalkQTE does not record audio.';
    const heard = heardStatus(sources);
    const heardSent = `${heard} ${heard.includes(' and ') ? 'are' : 'is'} sent to ${provider}`;
    // Turning cues off, or cues stopping on an error, ends the approval of
    // cues and not that of the audio: it is still sent and transcribed.
    const routingLine =
      processingConfigured &&
      !processingApproved &&
      !transcription?.audioApproved
        ? sourceSession
          ? `Audio from ${sourceSession} is sent to ${provider} once cue processing is enabled; until then nothing is transcribed. The microphone is not used. ${kept}`
          : `${heardSent} once cue processing is enabled; until then nothing is transcribed. ${kept}`
        : sourceSession
          ? `Audio from ${sourceSession} is sent to ${provider} for transcription. The microphone is not used. ${kept}`
          : `${heardSent} for transcription. ${kept}`;
    const stopTail = sourceSession
      ? ' Stop live session to end it.'
      : ` Stop live session to release ${stopReleases(sources)}.`;
    const retentionText = cannotSave(history)
      ? 'Nothing is saved on Stop. Export the transcript and notes afterwards.'
      : `Transcript saving follows Settings → Meetings, independently of cue processing. ${MEETING_SAVE_GUIDANCE} Check the status after Stop to confirm a save. Lab runs do not save meetings.`;
    // Transcription stopping ends the session; the microphone is released a
    // moment later. Until then it is still on, so say it is closing rather
    // than show live signal beside "Live session ended".
    const closing =
      !!transcription?.stopped && !preparing && state?.status === 'listening';
    // In a session nothing beside it says what is off: cues can be off too.
    const inSession =
      desktop && state?.status === 'off'
        ? 'Microphone off'
        : microphoneLabel(state);
    if (unified)
      return (
        <section
          className="microphone-panel is-live is-unified"
          aria-label="Microphone"
        >
          <div className="microphone-unified-bar">
            <div className="microphone-unified-status">
              <span className="microphone-status" role="status">
                {closing ? 'Closing' : inSession}
              </span>
              {state?.status === 'listening' && !closing && (
                <>
                  <span className="status-sep" aria-hidden="true">
                    ·
                  </span>
                  <span
                    className={`microphone-activity${
                      state.activity === 'active' ? ' is-active' : ''
                    }`}
                  >
                    <span
                      className={`status-dot ${state.activity}`}
                      aria-hidden="true"
                    />
                    {state.activity === 'active'
                      ? 'Signal detected'
                      : 'Quiet input'}
                  </span>
                </>
              )}
            </div>
            {action}
          </div>
          {preparing ? (
            <p className="microphone-unified-prep" role="status">
              {cancelling
                ? 'Start cancelled. Waiting for the start to finish before you can start again.'
                : 'Cancel start to prevent capture.'}
            </p>
          ) : (
            <details className="microphone-more is-unified-details">
              <summary>Routing, input &amp; transcript saving</summary>
              <div className="microphone-disclosures">
                <p>
                  {routingLine}
                  {stopTail}
                </p>
                <MicrophoneInput state={state} inline />
                <p className="microphone-retention">{retentionText}</p>
              </div>
            </details>
          )}
          {preparing && <MicrophoneInput state={state} />}
          {(error || state?.message) && (
            <p className="microphone-message" role="alert">
              {error || state?.message}
            </p>
          )}
        </section>
      );
    return (
      <section className="microphone-panel is-live" aria-label="Microphone">
        <div className="microphone-panel-body">
          <div className="microphone-heading">
            <div>
              <strong>
                {preparing ? 'Preparing live session' : 'Live session'}
              </strong>
              <span className="status-sep" aria-hidden="true">
                ·
              </span>
              <span className="microphone-status" role="status">
                {inSession}
              </span>
              {state?.status === 'listening' && (
                <>
                  <span className="status-sep" aria-hidden="true">
                    ·
                  </span>
                  <span
                    className={`microphone-activity${
                      state.activity === 'active' ? ' is-active' : ''
                    }`}
                  >
                    <span
                      className={`status-dot ${state.activity}`}
                      aria-hidden="true"
                    />
                    {state.activity === 'active'
                      ? 'Signal detected'
                      : 'Quiet input'}
                  </span>
                </>
              )}
            </div>
            {action}
          </div>
          <div className="microphone-disclosures">
            {preparing ? (
              <p role="status">
                {cancelling
                  ? 'Start cancelled. Waiting for the start to finish before you can start again.'
                  : 'Cancel start to prevent capture.'}
              </p>
            ) : (
              <p>
                {routingLine}
                {stopTail}
              </p>
            )}
            <MicrophoneInput state={state} />
            {!preparing && (
              <details className="microphone-more">
                <summary>Transcript saving details</summary>
                <p className="microphone-retention">{retentionText}</p>
              </details>
            )}
          </div>
          {(error || state?.message) && (
            <p className="microphone-message" role="alert">
              {error || state?.message}
            </p>
          )}
        </div>
      </section>
    );
  }
  const stopping =
    state?.status === 'stopping' ||
    (state?.status === 'error' && !state.canStart);
  const canStop =
    (active && state?.status !== 'error') || (!!error && !state) || stopping;
  if (compact)
    return (
      <section className="microphone-panel is-compact" aria-label="Microphone">
        <div className="microphone-panel-body">
          <div className="microphone-heading">
            <div>
              <strong>Microphone check</strong>
              <span className="status-sep" aria-hidden="true">
                ·
              </span>
              <span className="microphone-status" role="status">
                {error && !state
                  ? 'Status unavailable'
                  : microphoneLabel(state)}
              </span>
              {state?.status === 'listening' && (
                <>
                  <span className="status-sep" aria-hidden="true">
                    ·
                  </span>
                  <span
                    className={`microphone-activity${
                      state.activity === 'active' ? ' is-active' : ''
                    }`}
                  >
                    <span
                      className={`status-dot ${state.activity}`}
                      aria-hidden="true"
                    />
                    {state.activity === 'active'
                      ? 'Signal detected'
                      : 'Quiet input'}
                  </span>
                </>
              )}
            </div>
            <button
              ref={stopActionRef}
              className="secondary-button"
              data-stops
              disabled={
                !desktop || busy || stopping || (!canStop && !state?.canStart)
              }
              onClick={() => void stop()}
              aria-label="Stop microphone"
            >
              {stopping ? 'Stopping…' : 'Stop microphone'}
            </button>
          </div>
          {microphone.stopPending && state?.status !== 'stopping' && (
            <p aria-live="polite">Stop requested… waiting for microphone.</p>
          )}
          {(error || state?.message) && (
            <p
              className="microphone-message"
              role={error || state?.status === 'error' ? 'alert' : undefined}
            >
              {error || state?.message}
            </p>
          )}
        </div>
      </section>
    );
  const idle =
    !active &&
    !stopping &&
    !error &&
    state?.status !== 'error' &&
    !state?.message &&
    !microphone.stopPending;
  const description = sourceMayBeCapturing
    ? 'Shows whether your microphone picks up sound. Nothing from the microphone is recorded or transcribed. Audio from a selected application may still be captured; see Cue processing above.'
    : 'Shows whether your microphone picks up sound. Nothing is recorded or transcribed, and no system audio is used.';
  return (
    <section
      className={`microphone-panel${inSettings ? ' is-settings' : ''}${
        idle ? ' is-quiet' : ''
      }`}
      aria-label="Microphone"
    >
      <div className="microphone-panel-body">
        <div className="microphone-heading">
          <div>
            {inSettings ? (
              <h4 className="microphone-title">Microphone check</h4>
            ) : (
              <strong>Microphone check</strong>
            )}
            <span className="status-sep" aria-hidden="true">
              ·
            </span>
            <span className="microphone-status" role="status">
              {error && !state ? 'Status unavailable' : microphoneLabel(state)}
            </span>
            {state?.status === 'listening' && (
              <>
                <span className="status-sep" aria-hidden="true">
                  ·
                </span>
                <span
                  className={`microphone-activity${
                    state.activity === 'active' ? ' is-active' : ''
                  }`}
                >
                  <span
                    className={`status-dot ${state.activity}`}
                    aria-hidden="true"
                  />
                  {state.activity === 'active'
                    ? 'Signal detected'
                    : 'Quiet input'}
                </span>
              </>
            )}
          </div>
          <button
            className="secondary-button"
            disabled={
              !desktop || busy || stopping || (!canStop && !state?.canStart)
            }
            onClick={(event) => {
              // Stop takes the place of Start, and Start of Stop.
              dropSecondPress(event.nativeEvent);
              void (canStop ? stop() : start());
            }}
            aria-label={canStop ? 'Stop microphone' : 'Start microphone'}
          >
            {stopping
              ? 'Stopping…'
              : canStop
                ? 'Stop microphone'
                : 'Start microphone'}
          </button>
        </div>
        {idle ? (
          <>
            <p>{description}</p>
            <MicrophoneInput
              state={state}
              defaultDeviceName={microphone.defaultDeviceName}
              inSettings={inSettings}
            />
          </>
        ) : (
          <>
            <MicrophoneInput
              state={state}
              defaultDeviceName={microphone.defaultDeviceName}
              inSettings={inSettings}
            />
            <p>{description}</p>
          </>
        )}
        {active && state?.status !== 'error' && (
          <p>
            Use Stop microphone here or in the companion. Hiding the companion
            leaves the check running.
          </p>
        )}
        {microphone.stopPending && state?.status !== 'stopping' && (
          <p aria-live="polite">Stop requested… waiting for microphone.</p>
        )}
        {(error || state?.message) && (
          <p
            className="microphone-message"
            role={error || state?.status === 'error' ? 'alert' : undefined}
          >
            {error || state?.message}
          </p>
        )}
      </div>
    </section>
  );
}
