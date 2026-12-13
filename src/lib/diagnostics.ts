// What "Copy diagnostics" puts on the clipboard for a support request:
// versions, settings, states and fixed error codes. Every field is picked by
// name from a fixed list, so nothing a person said, wrote or chose by name
// can reach it: no transcript, notes, cues, focus, name, application or
// device names, file paths, or keys. Nothing is sent or stored; the person
// reads it, then copies it.
import type { Snapshot } from './types';
import { decisionDiagnosticLines } from './cueDecisionDiagnostics';
import {
  currentCueOutcomes,
  cueOutcomeCounts,
  cueOutcomeMessage,
  formatQuietReasons,
} from './cueOutcomes';
import type { ProcessingSnapshot } from './processing';
import {
  deviceTransports,
  isValidOsStatus,
  voiceProcessingFallbackStages,
  type MicrophoneSnapshot,
} from './microphone';
import type {
  CueUsage,
  KeyProvider,
  KeysStatus,
  ProviderPreferences,
  TranscriptionLanguage,
  TranscriptionProvider,
} from './providerKeys';

export const APP_VERSION = '0.1 alpha';

export interface DiagnosticsInput {
  desktop: boolean;
  session: Snapshot | null;
  processing: ProcessingSnapshot | null;
  microphone: MicrophoneSnapshot | null;
  keys: KeysStatus | null;
  usage: CueUsage | null;
  transcriptionProvider: TranscriptionProvider | null;
  language: TranscriptionLanguage | null;
  preferences?: ProviderPreferences | null;
  /** Whether a live session can start in this launch. */
  liveAvailable: boolean | null;
}

/** A fixed code, or `-`: free text never passes. */
function code(value: unknown): string {
  return typeof value === 'string' &&
    /^[A-Za-z][A-Za-z0-9_-]{0,39}$/.test(value)
    ? value
    : value === null || value === undefined
      ? '-'
      : 'other';
}

function currentMicrophoneBackend(
  input: DiagnosticsInput,
): [string, string, string] {
  const mic = input.microphone;
  const value = mic?.currentBackend;
  if (
    input.desktop &&
    mic?.status === 'listening' &&
    value &&
    typeof value === 'object'
  ) {
    const keys = Object.keys(value);
    if (keys.length === 1 && keys[0] === 'backend') {
      if (value.backend === 'voiceProcessingIO')
        return ['VoiceProcessingIO', '-', '-'];
      if (value.backend === 'cpal') return ['CPAL', '-', '-'];
    }
    if (
      keys.length === 2 &&
      keys.includes('backend') &&
      keys.includes('fallbackStage') &&
      value.backend === 'cpal'
    ) {
      const stage = voiceProcessingFallbackStages.find(
        (stage) => value.fallbackStage === stage,
      );
      if (stage) return ['CPAL', stage, '-'];
    }
    if (
      keys.length === 3 &&
      keys.includes('backend') &&
      keys.includes('fallbackStage') &&
      keys.includes('fallbackOsStatus') &&
      value.backend === 'cpal'
    ) {
      const stage = voiceProcessingFallbackStages.find(
        (stage) => value.fallbackStage === stage,
      );
      if (stage && isValidOsStatus(value.fallbackOsStatus)) {
        return ['CPAL', stage, String(value.fallbackOsStatus)];
      }
    }
  }
  return ['-', '-', '-'];
}

function hasExactly(value: object, keys: string[]): boolean {
  const own = Object.keys(value);
  return own.length === keys.length && keys.every((key) => own.includes(key));
}

/** `transport, rate Hz` for one default device, or `-`: no name passes. */
function routeDevice(value: unknown): string {
  if (
    !value ||
    typeof value !== 'object' ||
    !hasExactly(value, ['transport', 'sampleRate'])
  )
    return '-';
  const { transport, sampleRate } = value as {
    transport: unknown;
    sampleRate: unknown;
  };
  const label =
    transport === null
      ? 'unknown'
      : deviceTransports.find((known) => known === transport);
  const rate =
    sampleRate === null
      ? 'rate unknown'
      : typeof sampleRate === 'number' &&
          Number.isInteger(sampleRate) &&
          sampleRate >= 8_000 &&
          sampleRate <= 384_000
        ? `${sampleRate} Hz`
        : undefined;
  return label && rate ? `${label}, ${rate}` : '-';
}

/** The default input and output devices the microphone was opened beside. */
function currentMicrophoneRoute(
  input: DiagnosticsInput,
): [string, string, string] {
  const mic = input.microphone;
  const value = mic?.currentRoute;
  if (
    !input.desktop ||
    mic?.status !== 'listening' ||
    !value ||
    typeof value !== 'object' ||
    !hasExactly(value, ['input', 'output', 'sharedDevice'])
  )
    return ['-', '-', '-'];
  const shared = value.sharedDevice;
  return [
    routeDevice(value.input),
    routeDevice(value.output),
    typeof shared === 'boolean' ? flag(shared) : '-',
  ];
}

function count(value: unknown): string {
  return typeof value === 'number' && Number.isFinite(value)
    ? String(Math.round(value))
    : '-';
}

function flag(value: unknown): string {
  return value === true ? 'yes' : value === false ? 'no' : '-';
}

/** The report as plain lines of `name: value`. */
export function diagnosticsReport(input: DiagnosticsInput): string {
  const { session, processing, microphone, keys, preferences } = input;
  // Native usage is process-global and can outlive an evaluator. Do not
  // attribute it to a provider-free, simulated or different-provider session.
  // This is a display guard, not proof of session identity or model decisions.
  const processor = processing?.processor?.id;
  const expectedProcessor = input.usage?.provider
    ? {
        anthropic: 'anthropic-api',
        openai: 'openai-api',
        gemini: 'gemini-api',
      }[input.usage.provider]
    : undefined;
  const usage =
    session?.live && expectedProcessor && processor === expectedProcessor
      ? input.usage
      : null;
  const transcription = session?.transcription;
  const sources = session?.sources;
  const key = (provider: KeyProvider) => {
    const status = keys?.[provider];
    if (!status) return '-';
    return `${code(status.state)}${status.verified ? ', checked' : ''}`;
  };
  const spend = !usage
    ? '-'
    : usage.spentMicroUsd !== null && usage.spentMicroUsd !== undefined
      ? (usage.spentMicroUsd / 1e6).toFixed(3)
      : 'unavailable (custom model)';
  const [backend, fallbackStage, fallbackOsStatus] =
    currentMicrophoneBackend(input);
  const [routeInput, routeOutput, routeShared] = currentMicrophoneRoute(input);
  const lines: [string, string][] = [
    ['TalkQTE', APP_VERSION],
    ['Build', input.desktop ? 'desktop' : 'browser preview'],
    ['Live sessions available', flag(input.liveAvailable)],
    ['Deepgram key', key('deepgram')],
    ['ElevenLabs key', key('elevenlabs')],
    ['Anthropic key', key('anthropic')],
    ['OpenAI key', key('openai')],
    ['Gemini key', key('gemini')],
    ['Transcription provider', code(input.transcriptionProvider)],
    ['Cue provider', code(preferences?.cueProvider)],
    ['Custom cue model', flag(preferences?.effectiveCueCustom)],
    ['Custom notes model', flag(preferences?.effectiveNotesCustom)],
    ['Transcription language', code(input.language)],
    ['Companion shown', flag(session?.overlayEnabled)],
    ['Companion position', code(session?.companionPosition)],
    ['Question size', code(session?.questionSize)],
    ['Sensitivity', code(session?.sensitivity)],
    ['Keep the meeting', flag(session?.keepMeeting)],
    [
      'Session',
      session?.live ? 'live' : session?.simulated ? 'simulated' : 'none',
    ],
    ['Session status', code(session?.status)],
    [
      'Session length (min)',
      session?.live ? count((session.elapsedMs ?? 0) / 60_000) : '-',
    ],
    [
      'Transcript lines shown',
      session?.live ? count(session.transcript.length) : '-',
    ],
    ['Cues paused', flag(session?.cuesPaused)],
    ['Microphone source', flag(sources?.microphone)],
    [
      'Application source',
      flag(sources ? Boolean(sources.application) : undefined),
    ],
    ['Application attached', flag(sources?.applicationAttached)],
    ['Application stopped', code(sources?.applicationEnded)],
    ['Microphone unavailable', code(sources?.microphoneUnavailable)],
    [
      'Echo lines marked',
      count(sources?.echoDropped ?? (sources ? 0 : undefined)),
    ],
    ['Transcription service', code(transcription?.provider)],
    ['Transcription stopped', code(transcription?.stopped)],
    [
      'Transcription reconnects',
      count(transcription?.reconnects ?? (transcription ? 0 : undefined)),
    ],
    [
      'Speech lost to reconnects (s)',
      transcription ? count((transcription.lostMs ?? 0) / 1000) : '-',
    ],
    [
      'Audio dropped',
      flag(transcription ? Boolean(transcription.droppedAudio) : undefined),
    ],
    [
      'Transcription minutes left',
      count(
        (transcription as { minutesLeft?: number } | undefined)?.minutesLeft,
      ),
    ],
    ['Cue processing', code(processing?.phase)],
    ['Cue processor', code(processing?.processor?.id)],
    [
      'Cue processing approved',
      flag(processing ? Boolean(processing.approved) : undefined),
    ],
    ['Cue processing stopped', code(processing?.issue)],
    ['Capture', code(processing?.capture)],
    ['Application capture', code(processing?.source?.phase)],
    ['Application capture problem', code(processing?.source?.problem)],
    ['Microphone', code(microphone?.status)],
    ['Current microphone backend', backend],
    ['VoiceProcessingIO fallback stage', fallbackStage],
    ['VoiceProcessingIO fallback OSStatus', fallbackOsStatus],
    ['Default input device type', routeInput],
    ['Default output device type', routeOutput],
    ['Input and output on one device', routeShared],
    [
      'Cue requests',
      !usage
        ? '-'
        : usage.requestCap !== null && usage.requestCap !== undefined
          ? `${count(usage.requests)} of ${count(usage.requestCap)}`
          : count(usage.requests),
    ],
    ['Estimated cue spend (USD)', spend],
    ['Meeting notes', code(session?.meetingNotes)],
  ];
  const outcomes = input.desktop
    ? currentCueOutcomes(session, processing)
    : null;
  lines.push(['Session cue outcomes', cueOutcomeMessage(outcomes)]);
  if (outcomes) {
    lines.push([
      'Outcome count basis',
      'worker tickets, not HTTP requests or billing',
    ]);
    lines.push(['Model cue processor registered', flag(outcomes.registered)]);
    for (const [key, label] of cueOutcomeCounts)
      lines.push([label, String(outcomes[key])]);
    const quietReasons = formatQuietReasons(outcomes);
    if (quietReasons) lines.push(['Quiet reasons', quietReasons]);
    lines.push(['Last session stopping issue', outcomes.lastIssue ?? '-']);
  }
  lines.push(...decisionDiagnosticLines(session, processing));
  return lines.map(([name, value]) => `${name}: ${value}`).join('\n');
}
