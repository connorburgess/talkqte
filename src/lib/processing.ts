/** Native status and guarded capture/processing commands for the notebook.
 * Provider activation remains a separate gate; the app registers no evaluator. */
import type { CueDecisionDiagnostics } from './cueDecisionDiagnostics';
import { invoke } from '@tauri-apps/api/core';
import { listen } from '@tauri-apps/api/event';
import type { PlatformCapabilities } from './platform';

export interface ProcessingNote {
  provider: 'file' | 'granola' | 'history';
  sourceId: string;
  revision: number;
  title: string;
  sourceDate: string;
  /** Original trimmed character count when shortened to 2,000 characters. */
  originalChars?: number;
}
export type NoteSelection = Pick<
  ProcessingNote,
  'provider' | 'sourceId' | 'revision'
>;
export interface ProcessingScope {
  conversation: 'newSpeechOnly' | 'recentAndNewSpeech';
  notes: NoteSelection[];
}
export interface ProcessorSummary {
  id: string;
  revision: number;
  name: string;
  model: string;
  location: 'onDevice' | 'hosted';
  destination: string;
  dataPolicy: string;
  /** False when the review must not offer prior notes for this processor. */
  acceptsNotes?: boolean;
  /** Exact count required by an explicitly selected diagnostic. */
  requiredNoteCount?: 0 | 1;
  /** Where the session's audio goes for transcription once the review is
   * approved, when a cloud transcription service is selected. */
  audioDestination?: string;
}
export type ProcessingIssue =
  | 'scopeChanged'
  | 'inputLimit'
  | 'authentication'
  | 'credentials'
  | 'allowance'
  | 'keyRateLimited'
  | 'billing'
  | 'rateLimit'
  | 'unreachable'
  | 'timedOut'
  | 'invalidReply'
  | 'misconfigured'
  | 'devSettings'
  | 'callLimit'
  | 'labStopped'
  | 'labUnavailable'
  | 'keyRejected'
  | 'keyUnavailable'
  | 'requestLimit'
  | 'modelUnavailable'
  | 'otherModel'
  | 'worker'
  | null;
/** A stopping issue in saved cue outcomes. `spendLimit` is no longer produced
 * (the fixed session spend cap was removed); history saved before then still
 * loads. */
export type CueOutcomeIssue = ProcessingIssue | 'spendLimit';
export interface StopTarget {
  operation: string | null;
  microphone: string;
}
/** Fixed privacy-safe category for why a cue evaluation chose quiet. */
export type QuietReasonCategory =
  | 'garbledTranscript'
  | 'alreadyAnswered'
  | 'nothingActionable'
  | 'tooEarly'
  | 'other';

export type QuietReasonCounts = Partial<Record<QuietReasonCategory, number>>;

/** Session-bound engine outcomes, not provider billing or cue usefulness proof. */
export interface CueOutcomes {
  registered: boolean;
  dispatched: number;
  pending: number;
  quiet: number;
  shown: number;
  resolved: number;
  withdrawn: number;
  suppressed: number;
  stale: number;
  cancelled: number;
  errors: number;
  blocked: number;
  lastIssue: CueOutcomeIssue;
  /** Optional aggregate quiet-reason counts by fixed category only; omitted when empty. */
  quietReasons?: QuietReasonCounts;
}
export interface ProcessingSnapshot {
  /** Monotonic across sessions; late snapshots cannot restore an older state. */
  revision: number;
  session: string;
  /** Changes when permission, processor or source membership/revisions change. */
  scopeRevision: number;
  phase: 'off' | 'active' | 'paused' | 'unavailable' | 'stopping' | 'ended';
  capture: 'unknown' | 'starting' | 'running' | 'stopping' | 'off';
  stopTarget: StopTarget;
  startup: 'idle' | 'loading' | 'cancelling' | 'unknown';
  processor: ProcessorSummary | null;
  notes: ProcessingNote[];
  approved: ProcessingScope | null;
  issue: ProcessingIssue;
  lastDecision: 'quiet' | 'cue' | null;
  /** Absent in older/browser fixture snapshots; absence means unknown. */
  outcomes?: CueOutcomes;
  /** Optional current Engine memory only; absent means unknown. Never kept/exported. */
  decisionDiagnostics?: CueDecisionDiagnostics;
  /** What the transcription stream hears, in the processing review's
   * words, when a cloud transcription service is selected. */
  audioSources?: string;
  /** Conversation lines are being sent to the processor right now. */
  sending?: boolean;
  approvalBySetting?: boolean;
  /** macOS builds: the microphone alone, beside a combined capture. */
  microphone?: ProcessingSnapshot['capture'];
  /** macOS builds: the selected-application source. */
  source?: SourceCapture;
}
/** The selected-application source in a macOS build. Off only when
 * nothing was started or native cleanup was confirmed. */
export interface SourceCapture {
  phase:
    | 'off'
    | 'listing'
    | 'reviewing'
    | 'starting'
    | 'listening'
    | 'stopping'
    | 'cleanupFailed'
    | 'abandoned';
  mayBeCapturing: boolean;
  stalled: boolean;
  canRetry: boolean;
  application: string | null;
  problem: string | null;
  /** The review or operation, for the source's own Stop. */
  operation: string | null;
  /** The live session was started for this source alone; no microphone. */
  sourceSession: boolean;
  /** macOS builds: started by the launch setting, which stands
   * for the acknowledged scope notice. */
  bySetting?: boolean;
}
/** The microphone is off, or failed with its device released so a start may
 * follow. A failure still being cleaned up, or any open state, may capture.
 * The same rule the native controller uses. */
export function microphoneNotCapturing(
  state: { status: string; canStart: boolean } | null | undefined,
) {
  return (
    state?.status === 'off' || (state?.status === 'error' && state.canStart)
  );
}

/** The application a live session is running from alone, or null. Only
 * while that session's source is starting or capturing, and while both the
 * snapshot's and the microphone hook's own status read the microphone off:
 * the wording this drives says the microphone is not used. */
export function sourceOnlyApplication(
  snapshot: ProcessingSnapshot | null | undefined,
  microphone: { status: string; canStart: boolean } | null | undefined,
) {
  const source = snapshot?.source;
  if (
    !source?.sourceSession ||
    (source.phase !== 'starting' && source.phase !== 'listening') ||
    snapshot?.microphone !== 'off' ||
    !microphoneNotCapturing(microphone)
  )
    return null;
  return source.application || 'the selected application';
}

/** One sentence for the source, or null when there is nothing to say. Never
 * says that nothing is captured while the source may be capturing. */
export function describeSource(source: SourceCapture | null | undefined) {
  if (!source || source.phase === 'off') return null;
  const app = source.application || 'the selected application';
  switch (source.phase) {
    case 'listing':
      return 'Application audio: waiting for macOS to list applications.';
    case 'reviewing':
      return `Application audio: ${app} is selected but not started.`;
    case 'starting':
      return `Application audio from ${app} is starting.`;
    case 'listening':
      return source.bySetting
        ? `Application audio from ${app} is being captured, including all of its windows. Started by the TALKQTE_DEV_APPLICATION_SOURCE launch setting.`
        : `Application audio from ${app} is being captured, including all of its windows.`;
    case 'stopping':
      return source.stalled
        ? `macOS has not confirmed that application audio from ${app} stopped. It may still be captured.`
        : `Stopping application audio from ${app}. It may be captured until macOS confirms.`;
    case 'cleanupFailed':
      return `Stopping application audio from ${app} failed. It may still be captured. A retry exists only as a development command.`;
    case 'abandoned':
      return `Application audio from ${app} was never confirmed stopped. It may still be captured. Nothing in TalkQTE can stop it; whether quitting does has not been checked.`;
  }
}
/** The application-audio host's own status, from its development command.
 * Metadata only: application names, never audio or native identifiers. */
export interface ApplicationAudioStatus {
  revision: number;
  phase: SourceCapture['phase'];
  application: string | null;
  /** The review or operation, for Start and Stop. */
  operation: string | null;
  choices: { id: string; name: string; bundleId?: string }[];
  problem: string | null;
  /** The last attempt came from the development launch setting. */
  bySetting?: boolean;
  scopeNotice: string;
}
export type ApplicationAudioAction =
  | { kind: 'snapshot' }
  | { kind: 'list'; acknowledged: true }
  | { kind: 'cancelList' }
  | { kind: 'review'; source: string }
  | { kind: 'startSession'; review: string };

/** The same reasons in Windows' words: process loopback asks for no
 * permission and has no outside Stop control. */
function windowsSourceProblem(problem: string | null | undefined) {
  switch (problem) {
    case 'applicationEnded':
      return 'That application quit or can no longer be heard. Open it, then list applications again.';
    case 'audioCaptureFailed':
    case 'startFailed':
      return 'Windows did not start capturing that application. It needs Windows 10 version 2004 (build 19041) or later.';
    case 'streamFailed':
      return 'Windows stopped capturing that application soon after it started.';
    default:
      return undefined;
  }
}

/** Why the source's last attempt did not start, in words, for the platform
 * `os` names (macOS when it names none). */
export function sourceProblem(
  problem: string | null | undefined,
  os?: PlatformCapabilities['os'],
) {
  if (os === 'windows') {
    const windows = windowsSourceProblem(problem);
    if (windows !== undefined) return windows;
  }
  switch (problem) {
    case null:
    case undefined:
    case 'stopFailed':
    case 'removeFailed':
      // Cleanup problems are described with the source's phase.
      return null;
    case 'permissionDenied':
      return 'macOS did not allow it. Grant Screen & System Audio Recording to TalkQTE in System Settings, then list applications again.';
    case 'listFailed':
      return 'Applications could not be listed. Try again.';
    case 'sourceUnavailable':
      return 'That application is no longer available. List applications again.';
    case 'sessionBusy':
    case 'sessionHasSource':
      return 'Another session or the microphone is running. Stop it, then start again.';
    case 'permissionNeedsReopen':
      return 'macOS has not given this copy of TalkQTE Screen & System Audio Recording yet. If you just granted it, quit and reopen TalkQTE, then start again.';
    case 'applicationEnded':
      return 'That application quit or can no longer be captured. Open it, then list applications again.';
    case 'audioCaptureFailed':
      return 'macOS could not capture audio from that application.';
    case 'audioUnreadable':
      return 'Audio from that application arrived in a form TalkQTE cannot read.';
    case 'stoppedByMacOS':
      return 'Capture was stopped outside TalkQTE, for example from the menu bar.';
    case 'startFailed':
      return 'macOS did not start capturing that application.';
    case 'streamFailed':
      return 'macOS stopped capturing that application soon after it started.';
    case 'noLiveSession':
      return "The session ended before the application's audio began. Start again.";
    case 'clockRefused':
      return "TalkQTE could not line up the application's audio with the session's clock. Start again.";
    case 'noMatchingApplication':
      return 'No single running application has the exact name TALKQTE_DEV_APPLICATION_SOURCE gives. Nothing was started.';
    case 'devSettingInvalid':
      return 'TALKQTE_DEV_STOP_AFTER_S must be a whole number of seconds, so the launch setting started nothing.';
    case 'notInSession':
      return 'This live session was started without an application, so its review does not cover one. Stop it, then start a session with the microphone and the application.';
    case 'unavailable':
      return 'Application audio is unavailable: it needs live transcription. Add a Deepgram or ElevenLabs key in Settings → Providers & keys, then start again.';
    default:
      return 'Application audio did not start. Try again.';
  }
}

export interface ProcessingReview {
  id: string;
  session: string;
  scopeRevision: number;
  processor: ProcessorSummary;
  scope: ProcessingScope;
  notes: ProcessingNote[];
}
export type ExpectedScope = Pick<
  ProcessingSnapshot,
  'session' | 'scopeRevision'
>;
const expectedScope = ({ session, scopeRevision }: ExpectedScope) => ({
  session,
  scopeRevision,
});
export const noteKey = (note: NoteSelection) =>
  JSON.stringify([note.provider, note.sourceId, note.revision]);
export const processingApi = {
  snapshot: () => invoke<ProcessingSnapshot>('processing_snapshot'),
  /** macOS and Windows builds: Stop exactly this application source. */
  stopSource: (operation: string) =>
    invoke<unknown>('application_audio', {
      action: { kind: 'stop', operation },
    }).then(() => {}),
  /** macOS and Windows builds: the application-audio host's command. */
  applicationAudio: (action: ApplicationAudioAction) =>
    invoke<ApplicationAudioStatus>('application_audio', { action }),
  listenApplicationAudio: (receive: (status: ApplicationAudioStatus) => void) =>
    listen<ApplicationAudioStatus>('application-audio:changed', ({ payload }) =>
      receive(payload),
    ),
  listen: (receive: (snapshot: ProcessingSnapshot) => void) =>
    listen<ProcessingSnapshot>('processing:changed', ({ payload }) =>
      receive(payload),
    ),
  review: (expected: ExpectedScope, scope: ProcessingScope) =>
    invoke<ProcessingReview>('review_processing_scope', {
      expected: expectedScope(expected),
      scope,
    }),
  approve: (id: string) => invoke<void>('approve_processing_scope', { id }),
  cancel: (id: string) => invoke<void>('cancel_processing_review', { id }),
  disable: (expected: ExpectedScope) =>
    invoke<void>('revoke_processing', { expected: expectedScope(expected) }),
  pause: (expected: ExpectedScope, paused: boolean) =>
    invoke<void>('set_processing_paused', {
      expected: expectedScope(expected),
      paused,
    }),
  stop: ({ operation, microphone }: StopTarget, save = false) =>
    invoke<void>(
      'stop_capture',
      save
        ? { target: { operation, microphone }, save: true }
        : { target: { operation, microphone } },
    ),
};
