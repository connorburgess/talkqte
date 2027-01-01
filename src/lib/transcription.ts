import { knownPlatform } from './platform';

/** Where a live session's audio is transcribed, and the fixed code that
 * ended it. Only a development build with cloud transcription has one. */
export interface CloudTranscription {
  provider: string;
  stopped?: string;
  /** Some audio was not sent because the connection fell behind. */
  droppedAudio?: boolean;
  /** Replacement streams opened after connection problems, and the speech
   * (ms) lost with the failed ones. */
  reconnects?: number;
  /** Always sent by the app, 0 when a reconnect lost nothing; missing
   * means the loss is unknown. */
  lostMs?: number;
  /** Minutes of the meeting left before the session's transcription cap,
   * once ten or fewer remain. */
  minutesLeft?: number;
  /** The session's transcription consent holds, so its audio goes to the
   * provider, whether cues are on, paused or turned off. */
  audioApproved?: boolean;
}

/** Said as the session's transcription cap comes near, so a meeting does
 * not end on it unannounced. */
export function transcriptionLowText(
  transcription: CloudTranscription | undefined,
): string | null {
  const left = transcription?.minutesLeft;
  if (left === undefined || transcription?.stopped) return null;
  const when =
    left <= 0
      ? 'Transcription is about to reach'
      : `About ${left} ${left === 1 ? 'minute' : 'minutes'} of transcription ${left === 1 ? 'is' : 'are'} left before`;
  return `${when} this session's 480-minute cap; then the session ends. With your microphone and an application, each minute of the meeting uses two. Stop and start a new session to continue after it.`;
}

const STOP_REASONS: Record<string, string> = {
  auth: 'the service refused the API key or credential. Replace the key in Settings',
  key_unavailable:
    'your transcription key could not be read from the Keychain, or it was removed. Check it in Settings',
  quota:
    'the account cannot pay for more audio. Add credit in your transcription account',
  rate_limited: 'the service is limiting requests. Wait a minute',
  cap_reached: 'the transcription minute limit was reached',
  network: 'the connection failed or was lost. Check your internet connection',
  unavailable: 'the service is having a problem on its side',
  protocol: 'the service sent a reply TalkQTE could not read',
  closed: 'the service closed the connection',
  settings: 'the development transcription settings are not usable',
  withdrawn:
    'the transcription approval for this session ended, so audio stopped being sent',
  lab_ended: 'the lab run ended, so audio stopped being sent',
  stalled: 'the connection stopped responding',
};

/** Said while a session continues after a reconnect. Held audio is sent
 * to the replacement; only speech counted in `lostMs` leaves a gap. With
 * audio also dropped, a zero says nothing here: the drop notice covers it. */
export function transcriptionReconnectText(
  transcription: CloudTranscription | undefined,
): string | null {
  if (!transcription?.reconnects || transcription.stopped) return null;
  const lostMs = transcription.lostMs;
  const gap =
    lostMs === undefined
      ? ' The amount of speech not transcribed is unknown.'
      : lostMs <= 0
        ? transcription.droppedAudio
          ? ''
          : ' No speech was lost.'
        : lostMs < 1000
          ? ' Less than 1 s of speech was not transcribed.'
          : ` About ${Math.round(lostMs / 1000)} s of speech was not transcribed.`;
  const times =
    transcription.reconnects === 1
      ? 'once'
      : `${transcription.reconnects} times`;
  return `Transcription by ${transcription.provider} reconnected ${times} after a connection problem.${gap}`;
}

/** Said while a session continues after audio was dropped. */
export function transcriptionDropText(
  transcription: CloudTranscription | undefined,
): string | null {
  return transcription?.droppedAudio && !transcription.stopped
    ? `Some audio was not sent to ${transcription.provider} because the connection fell behind; lines from it are missing.`
    : null;
}

/** What the person is told when cloud transcription ends with a failure. */
export function transcriptionStopText(
  transcription: CloudTranscription | undefined,
): string | null {
  if (!transcription?.stopped) return null;
  let reason = STOP_REASONS[transcription.stopped] ?? 'it stopped unexpectedly';
  if (transcription.stopped === 'key_unavailable') {
    const os = knownPlatform()?.os;
    if (os === 'windows') {
      reason = `your ${transcription.provider} key could not be read from Windows Credential Manager, or it was removed. Check it in Settings`;
    } else if (os === 'linux') {
      reason = `your ${transcription.provider} key could not be read from the keyring, or it was removed. Check it in Settings`;
    } else {
      reason = `your ${transcription.provider} key could not be read from the Keychain, or it was removed. Check it in Settings`;
    }
  } else if (transcription.stopped === 'quota') {
    reason = `the account cannot pay for more audio. Add credit in your ${transcription.provider} account`;
  }
  return `Transcription by ${transcription.provider} stopped: ${reason}. The live session ended; nothing fell back to another transcription service.`;
}

/** The short description of where speech is transcribed. Once the session's
 * audio is approved that is so, whether cues are on, paused, turned off or
 * stopped; before that nothing is transcribed. */
export function transcribedWhere(
  transcription: CloudTranscription | undefined,
): string {
  const where = `transcribed by ${transcription?.provider ?? 'the transcription service'}`;
  return transcription?.audioApproved
    ? where
    : `${where} once cue processing is enabled`;
}

/** The capture sources a live session was started with, and how they are
 * doing. Metadata only. */
export interface SessionSources {
  microphone: boolean;
  /** The selected application's name, as listed. */
  application?: string;
  /** What the session hears, in the processing review's words, e.g. "your
   * microphone and Windows system audio (all apps except TalkQTE)". */
  heard?: string;
  /** The application began feeding the session. */
  applicationAttached?: boolean;
  /** Why the application is no longer heard while the microphone runs on. */
  applicationEnded?: string;
  /** Why the microphone is not heard while the call audio runs on alone. */
  microphoneUnavailable?: string;
  /** Microphone lines suppressed as likely repeats of the application. */
  echoDropped?: number;
  /** Those lines, shown marked until the person keeps or removes each. */
  echoes?: EchoLine[];
}

/** A microphone line suppressed as a likely echo of the application. */
export interface EchoLine {
  id: string;
  atMs: number;
  speaker: string;
  text: string;
  /** The person said it was theirs. */
  kept?: boolean;
}

/** Both the microphone and an application feed the session. */
export function bothSources(sources: SessionSources | undefined): boolean {
  return Boolean(sources?.microphone && sources.application);
}

/** The session runs on its call audio alone: the microphone never started. */
export function callAudioOnly(sources: SessionSources | undefined): boolean {
  return Boolean(
    sources &&
    !sources.microphone &&
    sources.application === 'System audio' &&
    sources.microphoneUnavailable,
  );
}

/** What a live session hears, capitalized for its status line, in the
 * processing review's words when the native side supplies them. An
 * application that stopped leaves the microphone alone. */
export function heardStatus(sources: SessionSources | undefined): string {
  if (bothSources(sources) && sources?.applicationEnded)
    return 'Your microphone';
  const heard =
    sources?.heard ??
    (bothSources(sources)
      ? 'your microphone and system audio'
      : 'your microphone');
  return heard.charAt(0).toUpperCase() + heard.slice(1);
}

/** What Stop releases: the call audio when the session runs on it alone. */
export function stopReleases(sources: SessionSources | undefined): string {
  return callAudioOnly(sources) ? 'the call audio' : 'the microphone';
}

/** The short status of a session heard through its call audio alone. */
export const CALL_AUDIO_ONLY_STATUS =
  'Call audio only · microphone unavailable';

/** Said while a session runs on its call audio alone, with how to fix it. */
export function microphoneUnavailableText(
  sources: SessionSources | undefined,
): string | null {
  if (!callAudioOnly(sources)) return null;
  // It was heard until then: saying it "did not start" would be untrue.
  if (sources?.microphoneUnavailable === 'disconnected')
    return 'The microphone stopped during this session, so your own voice is no longer transcribed. Only call audio is heard. Check that it is connected, then start a new session.';
  const fix =
    knownPlatform()?.os === 'windows'
      ? 'turn on Let desktop apps access your microphone in Windows Settings → Privacy & security → Microphone'
      : 'allow TalkQTE in System Settings → Privacy & Security → Microphone, or connect a microphone';
  return `The microphone did not start, so your own voice is not transcribed. Only call audio is heard. To fix it, ${fix}, then start a new session.`;
}

/** The transcript's first line: where its audio comes from. */
export function sourcesHeading(
  sources: SessionSources | undefined,
  transcription: CloudTranscription | undefined,
  hasDiarizedSpeakers = false,
): string | null {
  if (callAudioOnly(sources)) {
    return `Them: system audio · ${transcribedWhere(transcription)}. Your microphone is not heard.`;
  }
  if (!sources || !bothSources(sources)) return null;
  const remote =
    sources.application === 'System audio'
      ? 'system audio'
      : `audio from ${sources.application}`;
  if (hasDiarizedSpeakers) {
    return `You: your microphone · Remote speakers: ${remote} (click a speaker name to rename) · ${transcribedWhere(transcription)}.`;
  }
  return `You: your microphone · Them: ${remote} · ${transcribedWhere(transcription)}. The labels say where a line was heard, not who said it.`;
}

/** Said while a two-source session runs on without its application or system audio. */
export function applicationEndedText(
  sources: SessionSources | undefined,
): string | null {
  if (!sources || !bothSources(sources) || !sources.applicationEnded)
    return null;
  const isSystemAudio = sources.application === 'System audio';
  if (isSystemAudio && knownPlatform()?.os === 'windows') {
    if (sources.applicationEnded === 'unsupported') {
      return 'System audio needs Windows 10 version 2004 (build 19041) or later. Only your microphone is heard now.';
    }
    if (sources.applicationEnded === 'not_started') {
      return 'Windows did not start capturing system audio. Only your microphone is heard now.';
    }
  } else if (isSystemAudio) {
    if (sources.applicationEnded === 'unsupported') {
      return 'System audio requires macOS 14.2 or later. Only your microphone is heard now.';
    }
    if (sources.applicationEnded === 'permission_denied') {
      return 'System audio permission was not allowed. Check System Audio Recording Only for TalkQTE in System Settings → Privacy & Security. Only your microphone is heard now.';
    }
  }
  const what =
    sources.applicationEnded === 'not_started'
      ? 'did not start'
      : sources.applicationEnded === 'ended'
        ? 'stopped'
        : `stopped: ${STOP_REASONS[sources.applicationEnded] ?? 'it stopped unexpectedly'}`;
  if (isSystemAudio) {
    return `System audio ${what}. Only your microphone is heard now.`;
  }
  return `Audio from ${sources.application} ${what}. Only your microphone is heard now; Cue processing says why. Stop and start again to hear both.`;
}

/** Said once the echo guard has marked microphone lines. */
export function echoText(sources: SessionSources | undefined): string | null {
  const dropped = sources?.echoDropped ?? 0;
  if (!dropped) return null;
  const remote =
    sources?.application === 'System audio'
      ? 'system audio'
      : `${sources?.application ?? 'the application'}'s sound`;
  return `${dropped === 1 ? '1 microphone line looks' : `${dropped} microphone lines look`} like a repeat of ${remote} through your speakers. Your microphone is picking up the call: use headphones so only your own words count as yours. Those lines are marked in the transcript, not used for cues; keep or remove each there.`;
}

/** Concise one-line echo summary shown once a session has ended. */
export function endedEchoText(
  sources: SessionSources | undefined,
): string | null {
  const dropped = sources?.echoDropped ?? 0;
  if (!dropped) return null;
  return `${dropped} likely echo ${dropped === 1 ? 'line' : 'lines'} hidden from cues — review in Transcript.`;
}
