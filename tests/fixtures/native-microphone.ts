// Browser tests only. This replaces the entry point through a Playwright route;
// it never opens a device or ships in the application bundle.
import { fictionalPermissions } from './processing-permissions';
import * as granolaFixture from './native-granola';
import * as contextFixture from './native-context';
import * as providerKeysFixture from './native-provider-keys';
import * as meetingNotesFixture from './native-meeting-notes';
import * as meetingQaFixture from './native-meeting-qa';
import * as calendarAgendaFixture from './native-calendar-agenda';
import * as historyFixture from './native-meeting-history';
import * as screensFixture from './native-screens';
import * as screenReadingFixture from './native-screen-reading';
import * as preparedFixture from './native-prepared-meetings';
import * as speakerNamesFixture from './native-speaker-names';
import { mockIPC } from '@tauri-apps/api/mocks';
import {
  previewMergeSpeakers,
  speakerLabel,
} from '../../src/lib/speakerMerges';
import { emit } from '@tauri-apps/api/event';
import * as preview from '../../src/lib/preview';
import type { MicrophoneSnapshot } from '../../src/lib/microphone';
import type {
  DictationSnapshot,
  DictationTarget,
} from '../../src/lib/dictation';
import {
  clockTime,
  type Commands,
  type DockPreparedNotes,
  type ExportSelection,
  type ListPeekItem,
  type LiveList,
  type LiveStatus,
  type SessionMode,
  type Snapshot,
} from '../../src/lib/types';
import type {
  AvailableUpdate,
  UpdateHoldReason,
  UpdatePhase,
  UpdateStatus,
} from '../../src/lib/updates';
import type {
  ApplicationAudioAction,
  ApplicationAudioStatus,
  ProcessingSnapshot,
  StopTarget,
} from '../../src/lib/processing';

let pendingSessionExport: string | null = null;
const sessionExports: string[] = [];

let microphone: MicrophoneSnapshot = {
  revision: 0,
  status: 'off',
  activity: 'quiet',
  canStart: true,
  message: null,
  deviceName: null,
};
let defaultInputDevice: string | null = 'Studio USB microphone';
let dictation: DictationSnapshot = {
  revision: 0,
  status: 'off',
  target: null,
  canStart: true,
  message: null,
};
let dictationSeq = 0;
let dictationLastWords: string | null = null;
let heldDictationStop: Promise<void> | null = null;
let releaseDictationStop: (() => void) | undefined;
let startChecks = 0;
/** Notes and Focus as each session began, before a free draft replaced them. */
const startedFrom: { notes: string; focus: string[] }[] = [];
let dictationHoldStart = false;
let dictationRejectStart: string | null = null;
let dictationRejectStop: string | null = null;
const dictationCalls: { command: string; target?: DictationTarget }[] = [];
let session: Snapshot;
let processing: ProcessingSnapshot = {
  revision: 0,
  session: 'fictional-session',
  scopeRevision: 0,
  phase: 'off',
  capture: 'off',
  startup: 'idle',
  stopTarget: { operation: null, microphone: '0' },
  processor: null,
  notes: [],
  approved: null,
  issue: null,
  lastDecision: null,
};
let operation = 0;
let heldStart = new URLSearchParams(location.search).has('hold-start');
let releaseStart: (() => void) | undefined;
let startFailure = '';
let rejectSpeakerRename = new URLSearchParams(location.search).has(
  'reject-speaker-rename',
);
let heldCaptureStop = false;
let releaseCaptureStop: (() => void) | undefined;
let heldDrain = false;
let heldName = false;
let heldFocus = false;
let releaseFocus: (() => void) | undefined;
let completedFocus = 0;
const focusSubmissions: string[][] = [];
const nameSubmissions: (string | null)[] = [];
let heldPermission = false;
let releasePermission: (() => void) | undefined;
let releaseName: (() => void) | undefined;
let failCaptureStop = false;
let failProcessingSnapshot = new URLSearchParams(location.search).has(
  'fail-processing',
);
const initialProcessingSnapshots: ((value: ProcessingSnapshot) => void)[] = [];
let delayProcessingSnapshot = new URLSearchParams(location.search).has(
  'delay-processing',
);
const stopTargets: StopTarget[] = [];
/** Whether each stop_capture asked to keep the meeting (End and save). */
const stopSaves: boolean[] = [];
const applicationAudio: unknown[] = [];
/** The arguments of each start_live_session call. */
const liveStarts: unknown[] = [];
/** Each resume_live_session call, with the meeting title it continued. */
const homeAnswers: (boolean | null)[] = [];
let homeNotice: string | undefined;
const resumes: (string | null)[] = [];
// Opt-in macOS Calendar prompt settings and answers.
let calendarSettings = {
  enabled: false,
  status: 'off' as 'off' | 'connected' | 'denied' | 'unavailable',
};
let calendarGrantResult: 'connected' | 'denied' | 'off' = 'connected';
let calendarSettingsOpened = 0;
const calendarPromptAnswers: unknown[] = [];
/** The settings file, as the stand-in keeps it: set
 * `window.standInSavedSettings` before loading to start from saved values. */
const savedSettings = {
  status: { saving: 'on' } as {
    saving: string;
    error?: string;
    unread?: 'all' | 'some';
  },
  panels: { sidebarWidth: null, notesRatio: null } as {
    sidebarWidth: number | null;
    notesRatio: number | null;
  },
  panelWrites: 0,
  resets: 0,
  ...(
    window as typeof window & {
      standInSavedSettings?: Partial<{
        status: { saving: string; error?: string; unread?: 'all' | 'some' };
        panels: { sidebarWidth: number | null; notesRatio: number | null };
      }>;
    }
  ).standInSavedSettings,
};
// The call-starting prompt's settings and the companion's answers.
let callPrompt = {
  enabled: savedSettings.status.saving !== 'labRun',
  autoStart: false,
  notFor: [] as string[],
};

/** The menu bar item and the system's login item, as the stand-in plays
 * them: set `window.standInPresence` before loading to change them. No
 * login item is registered. */
const presence = {
  menuBar: true,
  keepRunning: true,
  openAtLogin: 'off' as 'off' | 'on' | 'needsApproval' | 'unavailable',
  approval: false,
  loginItemsOpened: 0,
  ...(
    window as typeof window & {
      standInPresence?: Partial<{
        menuBar: boolean;
        openAtLogin: 'off' | 'on' | 'needsApproval' | 'unavailable';
        approval: boolean;
      }>;
    }
  ).standInPresence,
};
const presenceReply = () => ({
  menuBar: presence.menuBar,
  keepRunning: presence.keepRunning,
  openAtLogin: presence.openAtLogin,
});

type StandInUpdatesConfig = {
  currentVersion?: string;
  configured?: boolean;
  labRun?: boolean;
  checkAtLaunch?: boolean;
  available?: AvailableUpdate | null;
  phase?: UpdatePhase;
  nextCheck?: 'upToDate' | { available: AvailableUpdate } | { error: string };
  nextInstall?: 'ok' | { error: string };
};

const initialUpdates = (
  window as typeof window & { standInUpdates?: StandInUpdatesConfig }
).standInUpdates;

const updatesState = {
  currentVersion: initialUpdates?.currentVersion ?? '0.1.0',
  configured: initialUpdates?.configured ?? true,
  labRun:
    initialUpdates?.labRun ?? new URLSearchParams(location.search).has('lab'),
  checkAtLaunch: initialUpdates?.checkAtLaunch ?? true,
  phase: (initialUpdates?.phase ??
    (initialUpdates?.available ? 'available' : 'idle')) as UpdatePhase,
  available: (initialUpdates?.available ?? null) as AvailableUpdate | null,
  downloadedBytes: undefined as number | undefined,
  totalBytes: undefined as number | undefined,
  error: undefined as string | undefined,
  nextCheck: (initialUpdates?.nextCheck ?? 'upToDate') as
    'upToDate' | { available: AvailableUpdate } | { error: string },
  nextInstall: (initialUpdates?.nextInstall ?? 'ok') as
    'ok' | { error: string },
  restarts: 0,
  checks: 0,
};

function currentUpdateHold(): UpdateHoldReason | null {
  if (
    session?.live &&
    (session.status === 'running' || session.status === 'paused')
  ) {
    return 'liveSession';
  }
  if (
    dictation.status === 'starting' ||
    dictation.status === 'listening' ||
    dictation.status === 'stopping'
  ) {
    return 'dictation';
  }
  if (
    microphone.status === 'starting' ||
    microphone.status === 'listening' ||
    microphone.status === 'stopping'
  ) {
    return 'microphone';
  }
  return null;
}

function currentUpdateStatus(): UpdateStatus {
  const hold = currentUpdateHold();
  if (hold) {
    return {
      currentVersion: updatesState.currentVersion,
      configured: updatesState.configured,
      checkAtLaunch: updatesState.labRun ? false : updatesState.checkAtLaunch,
      labRun: updatesState.labRun,
      phase: updatesState.available ? 'deferred' : 'idle',
      hold,
      available: null,
    };
  }
  const phase =
    updatesState.available && updatesState.phase === 'deferred'
      ? 'available'
      : updatesState.phase;
  return {
    currentVersion: updatesState.currentVersion,
    configured: updatesState.configured,
    checkAtLaunch: updatesState.labRun ? false : updatesState.checkAtLaunch,
    labRun: updatesState.labRun,
    phase,
    hold: null,
    available: updatesState.available,
    downloadedBytes: updatesState.downloadedBytes,
    totalBytes: updatesState.totalBytes,
    error: updatesState.error,
  };
}

let lastEmittedUpdateHold: UpdateHoldReason | null = null;
async function emitUpdates() {
  await emit('updates:changed', structuredClone(currentUpdateStatus()));
}

const callPromptAnswers: unknown[] = [];
const callEndPromptAnswers: unknown[] = [];
// A fictional application-audio host: no OS listing, prompt or capture.
let host: ApplicationAudioStatus | null = null;
let hostRefusal: string | null = null;
let hostReview = 0;
function hostUpdate(value: Partial<ApplicationAudioStatus>) {
  host = { ...host!, ...value, revision: host!.revision + 1 };
  return structuredClone(host);
}
function hostAction(action: ApplicationAudioAction) {
  switch (action.kind) {
    case 'snapshot':
      return structuredClone(host!);
    case 'list':
      return hostUpdate({ phase: 'listing', choices: [], problem: null });
    case 'cancelList':
      return hostUpdate({ phase: 'off' });
    case 'review': {
      const choice = host!.choices.find((item) => item.id === action.source);
      if (!choice) throw 'unknown_source';
      return hostUpdate({
        phase: 'reviewing',
        application: choice.name,
        operation: `fictional-review-${++hostReview}`,
        problem: null,
      });
    }
    case 'startSession':
      if (action.review !== host!.operation) throw 'changed';
      if (hostRefusal) {
        const problem = hostRefusal;
        hostRefusal = null;
        return hostUpdate({ phase: 'off', operation: null, problem });
      }
      return hostUpdate({ phase: 'starting', choices: [] });
    default:
      return structuredClone(host!);
  }
}
/** The notebook's answers about lines marked as a likely echo. */
const echoAnswers: unknown[] = [];
const markRequests: Commands['mark_transcript_line'][] = [];
let markGate: Promise<void> | null = null;
let openMarkGate: (() => void) | null = null;
let markRefusal = '';
/** As Rust: a mark lasts while its session runs and its line is shown. */
function liveMarks(next: Snapshot) {
  if (!next.live || next.status !== 'running') return [];
  const lines = new Set(
    [
      ...next.transcript.filter((line) => !line.partial),
      ...(next.sources?.echoes ?? []).filter((echo) => echo.kept),
    ].map((line) => line.id),
  );
  return (next.markedLines ?? []).filter((id) => lines.has(id));
}
/** Native reports its status on a tick, so the window can still show a start
 * as loading after it ended. */
let heldStatus = false;
let heldNotes: Promise<void> | undefined;
let releaseNotes: (() => void) | undefined;
async function sendProcessing(value: Partial<ProcessingSnapshot>) {
  processing = {
    ...processing,
    ...value,
    revision: value.revision ?? processing.revision + 1,
  };
  if (
    !heldStatus &&
    !new URLSearchParams(location.search).has('no-processing-events')
  )
    await emit('processing:changed', structuredClone(processing));
}
const permissionFixture = fictionalPermissions(
  () => processing,
  async (value) => {
    await sendProcessing(value);
    if (session?.live)
      await publish({
        cuesPaused: value.phase === 'paused',
        cue: null,
        // The audio's approval outlives the cues': turning cues off keeps it.
        ...(value.approved && session.transcription
          ? {
              transcription: { ...session.transcription, audioApproved: true },
            }
          : {}),
      });
  },
);
if (new URLSearchParams(location.search).has('processor'))
  processing = {
    ...processing,
    ...permissionFixture.configuration(
      new URLSearchParams(location.search).has('hosted'),
      new URLSearchParams(location.search).has('audio'),
    ),
  };
async function endLivePublish() {
  const empty =
    session.transcript.length === 0 && session.notes.trim().length === 0;
  // As native: ready again shows the person's own waiting notes, as other text.
  const old = session;
  const draft = empty ? preparedFixture.takeFreeCopyForReady() : null;
  const text = (old.text ?? 0) + 1;
  if (draft) replacedMeetings.set(text, null);
  const stored = preparedFixture.preparationStarted();
  await publish(
    empty
      ? {
          live: false,
          status: 'ready',
          elapsedMs: 0,
          durationMs: 0,
          title: '',
          description: '',
          autoStarted: false,
          cuesPaused: false,
          cue: null,
          sources: undefined,
          ...(draft && {
            ...draft,
            text,
            meetingTitle: undefined,
            replaced: [
              ...(old.replaced ?? []),
              {
                title: old.meetingTitle,
                text,
                notes: stored?.notes,
                focus: stored?.focus && [...stored.focus],
              },
            ],
          }),
        }
      : { status: 'ended', cue: null, cuesPaused: false },
  );
}
async function completeCaptureStop() {
  await send({
    status: 'off',
    canStart: true,
    activity: 'quiet',
    message: null,
  });
  await endLivePublish();
  await sendProcessing({
    capture: 'off',
    phase: 'ended',
    approved: null,
    scopeRevision: processing.scopeRevision + 1,
  });
}
async function beginStart(
  meetingTitle?: string,
  checkOnly = false,
  resuming = false,
) {
  operation += 1;
  const id = operation.toString(16).padStart(64, '0');
  await sendProcessing({
    startup: 'loading',
    stopTarget: { operation: id, microphone: String(operation) },
  });
  if (heldStart) {
    heldStart = false;
    await new Promise<void>((resolve) => {
      releaseStart = resolve;
    });
  }
  const cancelled = processing.startup === 'cancelling';
  await sendProcessing({ startup: 'idle' });
  if (cancelled) throw new Error('Live session start was cancelled.');
  if (startFailure) {
    const failure = startFailure;
    startFailure = '';
    throw new Error(failure);
  }
  if (checkOnly) {
    startChecks += 1;
    return;
  }
  // Native aborts a dictation the notebook did not end first.
  if (dictation.status !== 'off') await dictationOff();
  const preparation = preparedFixture.preparationStarted();
  // A refused start leaves the prepared meeting selected.
  if (!resuming) preparedFixture.beginStart();
  startedFrom.push({ notes: session.notes, focus: [...session.focus] });
  const old = session;
  const savedId = historyFixture.currentSavedId(historySession);
  const draft = resuming ? null : preparedFixture.takeFreeCopyForStart();
  const text = (old.text ?? 0) + 1;
  if (draft) replacedMeetings.set(text, savedId ?? null);
  const stored =
    draft &&
    (historyFixture.addLastEdits(historySession, old, emptied) ?? preparation);
  await startLive(
    { meetingTitle },
    draft && {
      ...draft,
      text,
      replaced: [
        ...(old.replaced ?? []),
        {
          title: old.meetingTitle,
          text,
          notes: stored?.notes,
          focus: stored?.focus && [...stored.focus],
        },
      ],
    },
  );
  if (heldPermission) {
    heldPermission = false;
    await send({
      status: 'starting',
      activity: 'quiet',
      canStart: false,
      message: 'Waiting for microphone permission…',
      deviceName: null,
    });
    await sendProcessing({ capture: 'starting' });
    await new Promise<void>((resolve) => {
      releasePermission = resolve;
    });
    if (processing.phase === 'ended')
      throw new Error('Live session start was cancelled.');
  }
}

let resolveSnapshot: ((value: MicrophoneSnapshot) => void) | undefined;
let rejectStop = false;
let rejectCuePause = false;
let delayStop = false;
let releaseStop: (() => void) | undefined;
let delayQuestionResponse = false;
let releaseQuestionResponse: (() => void) | undefined;
const calls: string[] = [];
const delayed = new URLSearchParams(location.search).has('delay-microphone');
// With ?live, the build and launch report live transcription as available.
// (?cloud is the same: every live transcription is cloud transcription.)
const liveAvailable = ['live', 'cloud'].some((key) =>
  new URLSearchParams(location.search).has(key),
);
const liveFromKeys = new URLSearchParams(location.search).has('live-from-keys');
Object.defineProperty(window, 'isTauri', { value: true, configurable: true });

let checkStartRevision = 0;
async function send(value: Partial<MicrophoneSnapshot>) {
  microphone = { ...microphone, revision: microphone.revision + 1, ...value };
  if (value.status === 'starting') checkStartRevision = microphone.revision;
  await emit('microphone:changed', microphone);
  const hold = currentUpdateHold();
  if (hold !== lastEmittedUpdateHold) {
    lastEmittedUpdateHold = hold;
    await emitUpdates();
  }
}

const dictationOff = () =>
  sendDictation({
    status: 'off',
    target: null,
    canStart: true,
    message: null,
  });

async function sendDictated(target: DictationTarget, text: string) {
  dictationSeq += 1;
  await emit('dictation:text', { target, seq: dictationSeq, text });
}

async function sendDictation(value: Partial<DictationSnapshot>) {
  dictation = { ...dictation, revision: dictation.revision + 1, ...value };
  await emit('dictation:changed', structuredClone(dictation));
  const hold = currentUpdateHold();
  if (hold !== lastEmittedUpdateHold) {
    lastEmittedUpdateHold = hold;
    await emitUpdates();
  }
}

// Stands in for the Rust live session: no device, stream, or transcription.
/** Counts sessions, as Rust's session number does, for kept meetings. */
let historySession = 0;
/** Native refuses a save for text that is no longer open. */
function checkText(text: number) {
  if (text === (session?.text ?? 0)) return;
  refusedSaves += 1;
  throw 'Other notes are open now.';
}
let refusedSaves = 0;
/** Whether the window's own last save left the field blank. */
const emptied = { notes: false, focus: false };
/** The saved meetings that text replaced by a start came from, by number. */
const replacedMeetings = new Map<number, string | null>();
let storedPreparedNotes: DockPreparedNotes | null = null;
let notesPeekOpen = false;
let notesPeekCueId: string | null = null;
let transcriptPeekOpen = false;
let transcriptPeekCueId: string | null = null;
let companionTranscriptHeight: number | null = null;
let listPeekOpen = false;
const listOffCalls: boolean[] = [];
let listPeekTall = false;
/** Item changes seen in the dock: id -> changedAtMs when the peek was open. */
const listSeen = new Map<string, number>();
const transcriptHeightCalls: number[] = [];
/** Mirrors engine::TRANSCRIPT_PEEK_LINES. */
const TRANSCRIPT_PEEK_LINES = 120;

function hasPreparedContent(prepared: DockPreparedNotes | null): boolean {
  if (!prepared) return false;
  const hasNotes = prepared.notes.trim().length > 0;
  const hasFocus = (prepared.focus ?? []).some(
    (line) => line.trim().length > 0,
  );
  const hasPrior = (prepared.priorNotes ?? []).some(
    (item) => item.title.trim().length > 0 || item.excerpt.trim().length > 0,
  );
  return hasNotes || hasFocus || hasPrior;
}

function projectCueSnapshot(base: Snapshot): Snapshot {
  const liveRunning = !!base.live && base.status === 'running';
  const hasPrepared = liveRunning && hasPreparedContent(storedPreparedNotes);
  if (notesPeekOpen) {
    const currentCueId = base.cue?.id ?? null;
    const newCueArrived =
      currentCueId !== null && currentCueId !== notesPeekCueId;
    if (
      !base.overlayEnabled ||
      !hasPrepared ||
      !!base.callEndPrompt ||
      newCueArrived
    ) {
      notesPeekOpen = false;
      notesPeekCueId = null;
    } else if (currentCueId === null) {
      notesPeekCueId = null;
    }
  }
  if (transcriptPeekOpen) {
    const currentCueId = base.cue?.id ?? null;
    const newCueArrived =
      currentCueId !== null && currentCueId !== transcriptPeekCueId;
    if (
      !base.overlayEnabled ||
      !liveRunning ||
      !!base.callEndPrompt ||
      newCueArrived
    ) {
      transcriptPeekOpen = false;
      transcriptPeekCueId = null;
    } else if (currentCueId === null) {
      transcriptPeekCueId = null;
    }
  }
  const cueSnapshot: Snapshot = structuredClone(base);
  delete cueSnapshot.markedLines;
  const lines = base.transcript ?? [];
  if (liveRunning && lines.length > 0)
    cueSnapshot.transcriptCount = lines.length;
  else delete cueSnapshot.transcriptCount;
  if (transcriptPeekOpen && liveRunning) {
    cueSnapshot.transcriptPeekOpen = true;
    cueSnapshot.transcriptPeek = structuredClone(
      lines.slice(-TRANSCRIPT_PEEK_LINES),
    );
  } else {
    delete cueSnapshot.transcriptPeekOpen;
    delete cueSnapshot.transcriptPeek;
  }
  delete cueSnapshot.liveList;
  const list = base.liveList;
  const listOn = liveRunning && !!list;
  if (listPeekOpen && (!listOn || !base.overlayEnabled)) {
    listPeekOpen = false;
    listPeekTall = false;
  }
  if (listOn && list) {
    cueSnapshot.listOn = true;
    if (listPeekOpen) markListSeen(list);
    const unseen = list.items.filter(
      (item) => (listSeen.get(item.id) ?? -1) < item.changedAtMs,
    ).length;
    // Mirrors engine::live_list::dock_list_state: a list that is not
    // running shows its state, not a count.
    const state =
      list.phase === 'off' ||
      list.phase === 'paused' ||
      list.phase === 'stopped'
        ? list.phase
        : 'on';
    cueSnapshot.listState = state;
    if (state === 'stopped' && list.stopReason)
      cueSnapshot.listStopReason = list.stopReason;
    else delete cueSnapshot.listStopReason;
    if (unseen > 0 && state === 'on') cueSnapshot.listCount = unseen;
    else delete cueSnapshot.listCount;
    if (listPeekOpen) {
      cueSnapshot.listPeekOpen = true;
      if (listPeekTall) cueSnapshot.listPeekTall = true;
      cueSnapshot.listPeek = projectListPeek(list, base.elapsedMs);
    }
  }
  if (hasPrepared) cueSnapshot.hasPreparedNotes = true;
  else delete cueSnapshot.hasPreparedNotes;
  if (notesPeekOpen && hasPrepared && storedPreparedNotes) {
    cueSnapshot.notesPeekOpen = true;
    cueSnapshot.preparedNotes = structuredClone(storedPreparedNotes);
  } else {
    delete cueSnapshot.notesPeekOpen;
    delete cueSnapshot.preparedNotes;
  }
  return cueSnapshot;
}

function markListSeen(list: LiveList) {
  for (const item of list.items) listSeen.set(item.id, item.changedAtMs);
}

/** Mirrors engine::live_list's peek: open actions, decisions and questions,
 * newest first, then the current topic. */
function projectListPeek(list: LiveList, elapsedMs: number) {
  const order = ['action', 'decision', 'question'] as const;
  const items: ListPeekItem[] = [];
  const view = (item: LiveList['items'][number]): ListPeekItem => ({
    id: item.id,
    section: item.section,
    text: item.text,
    ...(item.owner ? { owner: item.owner } : {}),
    ...(item.you ? { you: true } : {}),
    ...(item.due ? { due: item.due } : {}),
    changedAtMs: item.changedAtMs,
    ...(item.citations.length > 0
      ? { line: item.citations[item.citations.length - 1].id }
      : {}),
  });
  for (const section of order) {
    if (!list.sections.includes(section)) continue;
    items.push(
      ...list.items
        .filter((item) => item.section === section && item.state === 'open')
        .sort((a, b) => b.changedAtMs - a.changedAtMs)
        .map(view),
    );
  }
  items.push(
    ...list.items
      .filter((item) => item.section === 'topic' && !item.current)
      .sort((a, b) => b.addedAtMs - a.addedAtMs)
      .map(view),
  );
  const topic = list.items.find(
    (item) => item.section === 'topic' && item.current,
  );
  if (topic) items.push({ ...view(topic), current: true });
  return {
    phase: list.phase,
    ...(list.updatedAtMs !== undefined
      ? { updatedAtMs: list.updatedAtMs }
      : {}),
    ...(list.stopReason ? { stopReason: list.stopReason } : {}),
    elapsedMs,
    items,
    sections: list.sections,
  };
}

async function publish(value: Partial<Snapshot>, forceSave = false) {
  const wasRunning = session?.status === 'running';
  if ('preparedNotes' in value) {
    storedPreparedNotes = value.preparedNotes
      ? structuredClone(value.preparedNotes)
      : null;
  }
  if (value.status === 'running' && session?.status !== 'running') {
    historyFixture.setEndedMarks([]);
    historySession += 1;
    preparedFixture.sessionRunning(historySession);
    historyFixture.clearEndPrompt();
    notesPeekOpen = false;
    notesPeekCueId = null;
    transcriptPeekOpen = false;
    transcriptPeekCueId = null;
    listPeekOpen = false;
    listPeekTall = false;
    listSeen.clear();
  }
  const next: Snapshot = {
    ...session,
    ...value,
    revision: Math.max(session.revision, 1_000) + 1,
    session: String(historySession),
  };
  // As in Rust: absent from Stop on.
  if (next.status !== 'running') {
    delete next.screenReading;
    if (next.transcription?.audioApproved) {
      next.transcription = { ...next.transcription };
      delete next.transcription.audioApproved;
    }
  }
  if (session && next.session !== session.session) delete next.markedLines;
  if (wasRunning && next.status !== 'running' && session.markedLines?.length)
    historyFixture.setEndedMarks(liveMarks(session));
  const marks = liveMarks(next);
  if (marks.length) next.markedLines = marks;
  else delete next.markedLines;
  delete next.hasPreparedNotes;
  delete next.notesPeekOpen;
  delete next.preparedNotes;
  delete next.transcriptCount;
  delete next.transcriptPeekOpen;
  delete next.transcriptPeek;
  delete next.listOn;
  delete next.listCount;
  delete next.listState;
  delete next.listStopReason;
  delete next.listPeekOpen;
  delete next.listPeekTall;
  delete next.listPeek;
  let historyChanged = false;
  if (value.status === 'running') {
    delete next.endPrompt;
  } else if (
    wasRunning &&
    next.live &&
    next.status === 'ended' &&
    !('endPrompt' in value)
  ) {
    delete next.callEndPrompt;
    const ended = historyFixture.onSessionEnded(
      next,
      historySession,
      forceSave,
    );
    if (ended.endPrompt) next.endPrompt = ended.endPrompt;
    else delete next.endPrompt;
    historyChanged = ended.changed;
  }
  session = next;
  const cuePayload = projectCueSnapshot(session);
  await emit('session:changed', session);
  await emit('cue:changed', cuePayload);
  if (historyChanged) await emit('meeting-history:changed');
  const hold = currentUpdateHold();
  if (hold !== lastEmittedUpdateHold) {
    lastEmittedUpdateHold = hold;
    await emitUpdates();
  }
}
/** A replay of a fictional conversation: no microphone, nothing captured.
 * The app labels it as simulated in its own words. Used by the lab recorder. */
async function simulate(value: Partial<Snapshot> = {}) {
  await publish({
    title: 'Simulated session',
    description: 'Simulated replay of a fictional conversation.',
    durationMs: 0,
    ...value,
    live: false,
    simulated: true,
    cuesPaused: false,
    status: 'running',
    elapsedMs: 0,
    transcript: [],
    cue: null,
  });
}
async function startLive(
  options?: { autoStarted?: boolean; meetingTitle?: string },
  draft?: Partial<Snapshot> | null,
) {
  const labRun = new URLSearchParams(location.search).has('lab');
  const autoApprove = !!processing.processor && !labRun;
  const cleanTitle = options?.meetingTitle?.trim() || undefined;
  await publish({
    ...draft,
    live: true,
    simulated: false,
    cuesPaused: false,
    autoStarted: !!options?.autoStarted,
    status: 'running',
    title: 'Live session',
    meetingTitle: cleanTitle,
    description: "Transcript lines from this session's transcription.",
    elapsedMs: 0,
    // As Rust: approving the review also approves the session's audio.
    transcription: {
      provider: 'Deepgram',
      ...(autoApprove ? { audioApproved: true } : {}),
    },
    model: autoApprove ? 'on' : undefined,
    // Rust sends u64::MAX for a live session, which has no end.
    durationMs: 18_446_744_073_709_552_000,
    transcript: [],
    cue: null,
    screenReading: screenReadingFixture.atStart(),
  });
  await send({ status: 'listening', activity: 'active', canStart: false });
  await sendProcessing({
    capture: 'running',
    phase: autoApprove ? 'active' : 'off',
    startup: 'idle',
    session: `fictional-session-${operation}`,
    approved: autoApprove ? { conversation: 'newSpeechOnly', notes: [] } : null,
    scopeRevision: processing.scopeRevision + 1,
  });
  calendarAgendaFixture.setLiveRunning(true);
}
async function say(text: string, question?: string) {
  const id = `t1-0-${session.transcript.length}`;
  const atMs = session.elapsedMs + 1_000;
  await publish({
    elapsedMs: atMs,
    transcript: [...session.transcript, { id, atMs, speaker: 'Speaker', text }],
    cue:
      question && !session.cuesPaused
        ? {
            id: `live:${id}`,
            kind: 'Owner',
            question,
            evidence: text,
            sourceId: id,
            remainingMs: 18_000,
            totalMs: 18_000,
            held: false,
            resolvedBy: null,
            note: null,
            aboutFocus: false,
          }
        : session.cue,
  });
}

/** The edge the native companion keeps; a test may set it before loading
 * with `window.standInEdge`. */
let companionEdge: 'top' | 'bottom' =
  (window as typeof window & { standInEdge?: 'top' | 'bottom' }).standInEdge ??
  'top';
/** How the native side answers the page's read of that edge: at once, held
 * until a test releases it, or with an error. Set with
 * `window.standInEdgeReply` before loading. */
const edgeReply = (
  window as typeof window & { standInEdgeReply?: 'hold' | 'fail' }
).standInEdgeReply;
let releaseEdge: ((edge: 'top' | 'bottom') => void) | null = null;
let edgeAsked = false;
speakerNamesFixture.configure(() => session, publish);
mockIPC(
  async (command, args) => {
    calls.push(command);
    if (
      new URLSearchParams(location.search).has('context-ordering') &&
      contextFixture.commands.includes(command)
    ) {
      return contextFixture.command(command, args);
    }
    if (
      new URLSearchParams(location.search).has('granola') &&
      granolaFixture.commands.includes(command)
    ) {
      return granolaFixture.command(command, args);
    }
    if (permissionFixture.commands.includes(command))
      return permissionFixture.command(command, args);
    if (providerKeysFixture.commands.includes(command))
      return providerKeysFixture.command(command, args);
    if (meetingQaFixture.commands.includes(command))
      return meetingQaFixture.command(command, args, session);
    if (screensFixture.commands.includes(command))
      return screensFixture.command(command, args, session);
    if (screenReadingFixture.commands.includes(command))
      return screenReadingFixture.command(
        command,
        args,
        session,
        microphone.status !== 'off' && microphone.status !== 'error',
      );
    if (calendarAgendaFixture.commands.includes(command))
      return calendarAgendaFixture.command(command, args);
    if (meetingNotesFixture.commands.includes(command))
      return meetingNotesFixture.command(command, args, publish, () => session);
    if (historyFixture.commands.includes(command)) {
      // As in Rust: kept meetings are not deleted during a live session.
      if (
        (command === 'delete_kept_meeting' ||
          command === 'delete_all_kept_meetings') &&
        session.live &&
        (session.status === 'running' || session.status === 'paused')
      )
        throw 'Delete meetings when no live session is running.';
      const activeSaved = historyFixture.currentSavedId(historySession);
      const hadPrompt = !!session.endPrompt;
      if (
        command === 'delete_all_kept_meetings' ||
        command === 'delete_kept_meeting'
      )
        await publish({
          replaced: session.replaced?.filter(
            ({ text }) =>
              command === 'delete_kept_meeting' &&
              replacedMeetings.get(text) !== (args as { id: string }).id,
          ),
        });
      const result = historyFixture.command(
        command,
        args,
        () => session,
        () => historySession,
      );
      if (
        command === 'keep_meeting_in_history' ||
        command === 'set_kept_meeting_archived' ||
        command === 'delete_kept_meeting' ||
        command === 'delete_all_kept_meetings' ||
        command === 'create_meeting_series' ||
        command === 'add_meetings_to_series' ||
        command === 'unlink_meeting_from_series'
      ) {
        if (
          activeSaved &&
          !historyFixture.currentSavedId(historySession) &&
          session.status === 'ended'
        ) {
          historySession += 1;
          meetingNotesFixture.meetingNotesTest.reset();
          // The person's own waiting notes come back.
          await publish({
            status: 'ready',
            live: false,
            transcript: [],
            ...preparedFixture.resetToHome(),
            meetingNotes: 'none',
            meetingTitle: undefined,
            clearedWorkingCopy: session.revision + 1,
            text: (session.text ?? 0) + 1,
            endPrompt: undefined,
          });
        } else if (hadPrompt) {
          const updated = historyFixture.currentEndPrompt(historySession);
          await publish({ endPrompt: updated ?? undefined });
        }
        // As in Rust, a deletion sends no history event: the page that asked
        // for it reads the list again.
        if (
          command !== 'delete_kept_meeting' &&
          command !== 'delete_all_kept_meetings'
        )
          await emit('meeting-history:changed');
      }
      if (
        command === 'set_auto_prior_context' ||
        command === 'set_kept_meeting_archived' ||
        command === 'delete_kept_meeting' ||
        command === 'delete_all_kept_meetings'
      ) {
        if (
          command === 'set_auto_prior_context' ||
          command === 'set_kept_meeting_archived'
        ) {
          historyFixture.refreshAutoContext(
            session.focus,
            session.title || null,
            session.status,
            session.live,
          );
        }
        await emit('context:changed', [
          ...(await preview.contextItemsNow()),
          ...historyFixture.selectedContextItems(),
        ]);
      }
      return result;
    }
    if (command === 'prepared_meeting_markers')
      return preparedFixture.handle(command, args);
    if (
      command === 'select_prepared_meeting' ||
      command === 'unselect_prepared_meeting'
    ) {
      preparedFixture.refuseIfAsked();
      const copy = preparedFixture.handle(command, args) as {
        notes: string;
        focus: string[];
        sessionMode: SessionMode;
      };
      // Like the native commands: prior context is ranked again, by the
      // selected meeting's title.
      const title =
        command === 'select_prepared_meeting'
          ? (args as Commands['select_prepared_meeting']).title
          : null;
      if (historyFixture.refreshAutoContext(copy.focus, title, 'ready', false))
        await emit('context:changed', [
          ...(await preview.contextItemsNow()),
          ...historyFixture.selectedContextItems(),
        ]);
      if (session && session.revision >= 1_000) {
        await publish({
          notes: copy.notes,
          focus: copy.focus,
          sessionMode: copy.sessionMode,
        });
      }
      await preparedFixture.answered();
      return copy;
    }
    switch (command) {
      case 'platform_capabilities': {
        // The macOS build unless a test names Windows or Linux.
        const os = new URLSearchParams(location.search).get('platform');
        const other = os === 'windows' || os === 'linux';
        return {
          os: other ? os : 'macos',
          microphone: true,
          applicationAudio: os !== 'linux',
          callPrompt: !other,
          calendarPrompts: !other,
          companionOverFullScreen: !other,
        };
      }
      case 'application_audio':
        // Record what the notebook asked for; answer as the fictional host
        // when a test has set one up.
        applicationAudio.push(structuredClone(args));
        if (!host) return null;
        return hostAction((args as { action: ApplicationAudioAction }).action);
      case 'processing_snapshot':
        if (delayProcessingSnapshot)
          return new Promise<ProcessingSnapshot>((resolve) =>
            initialProcessingSnapshots.push(resolve),
          );
        if (failProcessingSnapshot) {
          failProcessingSnapshot = false;
          throw new Error('unavailable');
        }
        return structuredClone(processing);
      case 'stop_capture': {
        const { target, save } = args as { target: StopTarget; save?: boolean };
        stopTargets.push(structuredClone(target));
        stopSaves.push(save === true);
        if (heldCaptureStop) {
          heldCaptureStop = false;
          await new Promise<void>((resolve) => {
            releaseCaptureStop = resolve;
          });
        }
        if (
          target.operation !== processing.stopTarget.operation ||
          target.microphone !== processing.stopTarget.microphone
        )
          throw new Error('capture_changed');
        // As native: accepted, with nothing starting or live to stop.
        if (heldStatus && processing.startup === 'idle' && !session.live)
          return;
        if (failCaptureStop) {
          failCaptureStop = false;
          throw new Error('unavailable');
        }
        if (
          processing.startup === 'loading' ||
          processing.startup === 'cancelling'
        ) {
          await sendProcessing({ startup: 'cancelling' });
          return;
        }
        await send({ status: 'stopping', canStart: false, activity: 'quiet' });
        await sendProcessing({ phase: 'stopping', capture: 'stopping' });
        if (!heldDrain) await completeCaptureStop();
        return;
      }
      case 'snapshot':
        return new URLSearchParams(location.search).get('window') === 'cue'
          ? projectCueSnapshot(session)
          : structuredClone(session);
      case 'set_companion_notes_peek': {
        const { open } = args as Commands['set_companion_notes_peek'];
        if (!open) {
          if (notesPeekOpen) {
            notesPeekOpen = false;
            notesPeekCueId = null;
            await publish({});
          }
          return;
        }
        if (!session.overlayEnabled) {
          throw new Error(
            'Show the companion in Settings before peeking prepared notes.',
          );
        }
        if (!session.live || session.status !== 'running') {
          throw new Error(
            'Prepared-notes peek is available only during a live session.',
          );
        }
        if (session.callEndPrompt) {
          throw new Error(
            'Answer the call-ended prompt before peeking prepared notes.',
          );
        }
        if (!hasPreparedContent(storedPreparedNotes)) {
          throw new Error(
            'Add notes, focus lines, or prior notes before peeking.',
          );
        }
        if (!notesPeekOpen) {
          transcriptPeekOpen = false;
          listPeekOpen = false;
          listPeekTall = false;
          transcriptPeekCueId = null;
          notesPeekOpen = true;
          notesPeekCueId = session.cue?.id ?? null;
          await publish({});
        }
        return;
      }
      case 'set_companion_transcript_peek': {
        const { open } = args as Commands['set_companion_transcript_peek'];
        if (!open) {
          if (transcriptPeekOpen) {
            transcriptPeekOpen = false;
            transcriptPeekCueId = null;
            await publish({});
          }
          return;
        }
        if (!session.overlayEnabled) {
          throw new Error(
            'Show the companion in Settings before opening the transcript.',
          );
        }
        if (!session.live || session.status !== 'running') {
          throw new Error(
            'The transcript peek is available only during a live session.',
          );
        }
        if (session.callEndPrompt) {
          throw new Error(
            'Answer the call-ended prompt before opening the transcript.',
          );
        }
        if (!transcriptPeekOpen) {
          notesPeekOpen = false;
          notesPeekCueId = null;
          listPeekOpen = false;
          listPeekTall = false;
          transcriptPeekOpen = true;
          transcriptPeekCueId = session.cue?.id ?? null;
          await publish({});
          if (companionTranscriptHeight !== null) {
            await emit(
              'companion:transcript_height',
              companionTranscriptHeight,
            );
          }
        }
        return;
      }
      case 'set_live_list_off': {
        const { off } = args as Commands['set_live_list_off'];
        if (!session.live || session.status !== 'running' || !session.liveList)
          throw new Error(
            'The live list is available only during a live session that keeps one.',
          );
        listOffCalls.push(off);
        await publish({
          liveList: {
            ...session.liveList,
            phase: off
              ? 'off'
              : session.liveList.updatedAtMs
                ? 'updated'
                : 'waiting',
          },
        });
        return;
      }
      case 'set_companion_list_peek': {
        const { open, tall } = args as Commands['set_companion_list_peek'];
        if (!open) {
          if (listPeekOpen) {
            listPeekOpen = false;
            listPeekTall = false;
            await publish({});
          }
          return;
        }
        if (
          !session.live ||
          session.status !== 'running' ||
          !session.liveList
        ) {
          throw new Error(
            'The live list is available only during a live session that keeps one.',
          );
        }
        listPeekOpen = true;
        listPeekTall = !!tall;
        notesPeekOpen = false;
        notesPeekCueId = null;
        transcriptPeekOpen = false;
        transcriptPeekCueId = null;
        await publish({});
        return;
      }
      case 'set_companion_transcript_height': {
        const { height } = args as { height: number };
        if (
          typeof height !== 'number' ||
          !Number.isFinite(height) ||
          height <= 0
        ) {
          throw new Error('Choose a valid transcript height.');
        }
        const workMax = (
          window as typeof window & { standInTranscriptMaxHeight?: number }
        ).standInTranscriptMaxHeight;
        const upper =
          typeof workMax === 'number' && Number.isFinite(workMax)
            ? Math.min(520, workMax)
            : 520;
        const clamped =
          upper <= 232
            ? Math.max(1, upper)
            : Math.min(upper, Math.max(232, Math.round(height)));
        companionTranscriptHeight = clamped;
        transcriptHeightCalls.push(clamped);
        await emit('companion:transcript_height', clamped);
        return clamped;
      }
      case 'build_info': {
        const mode = new URLSearchParams(location.search).get('build-info');
        if (mode === 'error') throw new Error('Build identity unavailable.');
        return {
          version: '0.1.0',
          commit: '1234567890abcdef1234567890abcdef12345678',
          dirty: mode === 'dirty',
          profile: 'debug',
          target: 'aarch64-apple-darwin',
          sourceDateEpoch: null,
        };
      }
      case 'drag_companion':
        // The browser has no native window to move: the call is recorded in
        // `calls`, and `liveTest.putDown` stands for the drop.
        return true;
      case 'companion_anchor':
        edgeAsked = true;
        if (edgeReply === 'fail')
          throw new Error('The session is unavailable.');
        if (edgeReply === 'hold')
          return new Promise((resolve) => {
            releaseEdge = resolve;
          });
        return companionEdge;
      case 'microphone_snapshot':
        return delayed
          ? new Promise<MicrophoneSnapshot>((resolve) => {
              resolveSnapshot = resolve;
            })
          : structuredClone(microphone);
      case 'default_input_device_name':
        return defaultInputDevice;
      case 'start_microphone':
        await send({
          status: 'starting',
          canStart: false,
          message: 'Waiting for microphone permission…',
          deviceName: null,
        });
        return;
      case 'stop_microphone': {
        if (delayStop) {
          delayStop = false;
          await new Promise<void>((resolve) => {
            releaseStop = resolve;
          });
        }
        const seen = (args as { observedRevision?: number } | undefined)
          ?.observedRevision;
        if (
          seen != null &&
          (seen < checkStartRevision || seen > microphone.revision)
        )
          return;
        if (rejectStop) {
          rejectStop = false;
          throw new Error(
            'Microphone controls are unavailable. Try Stop microphone again.',
          );
        }
        await send({
          status: 'stopping',
          canStart: false,
          activity: 'quiet',
          message: null,
        });
        return;
      }
      case 'note_dictation_snapshot':
        return structuredClone(dictation);
      case 'start_note_dictation': {
        const { target } = args as { target: DictationTarget };
        dictationCalls.push({ command: 'start_note_dictation', target });
        if (dictationRejectStart) {
          const msg = dictationRejectStart;
          dictationRejectStart = null;
          throw new Error(msg);
        }
        if (session?.live && session.status === 'running') {
          throw new Error('Stop the live session before dictating.');
        }
        if (
          microphone.status !== 'off' &&
          !(microphone.status === 'error' && microphone.canStart)
        ) {
          throw new Error('Stop the microphone check before dictating.');
        }
        dictationSeq = 0;
        await sendDictation({
          status: 'starting',
          target,
          canStart: false,
          message: 'Checking microphone access…',
        });
        if (!dictationHoldStart) {
          await sendDictation({
            status: 'listening',
            target,
            canStart: false,
            message: null,
          });
        }
        dictationHoldStart = false;
        return;
      }
      case 'stop_note_dictation':
        dictationCalls.push({ command: 'stop_note_dictation' });
        if (dictationRejectStop) {
          const msg = dictationRejectStop;
          dictationRejectStop = null;
          throw new Error(msg);
        }
        if (dictation.status !== 'listening') return;
        await sendDictation({ status: 'stopping' });
        await heldDictationStop;
        if (dictation.target && dictationLastWords)
          await sendDictated(dictation.target, dictationLastWords);
        dictationLastWords = null;
        await dictationOff();
        return;
      case 'set_session_mode': {
        if (new URLSearchParams(location.search).has('reject-session-mode'))
          throw new Error('Session type could not be changed. Try again.');
        if (session.status === 'running' || session.status === 'paused')
          throw new Error('Stop the session before changing its mode.');
        const { mode, text } = args as Commands['set_session_mode'];
        checkText(text);
        preparedFixture.sessionModeChanged(
          mode,
          !!(session && session.revision >= 1_000 && session.live),
        );
        preview.command('set_session_mode', { mode, text });
        if (session.revision >= 1_000) await publish({ sessionMode: mode });
        return;
      }
      case 'set_focus': {
        const { lines, text } = args as Commands['set_focus'];
        focusSubmissions.push([...lines]);
        if (heldFocus) {
          heldFocus = false;
          await new Promise<void>((resolve) => {
            releaseFocus = resolve;
          });
        }
        try {
          checkText(text);
          const out = preview.command('set_focus', { lines, text });
          emptied.focus = lines.length === 0;
          preparedFixture.focusChanged(lines, !!session?.live);
          if (
            historyFixture.refreshAutoContext(
              lines,
              session.title || null,
              session.status,
              session.live,
            )
          ) {
            await emit('context:changed', [
              ...(await preview.contextItemsNow()),
              ...historyFixture.selectedContextItems(),
            ]);
          }
          return out;
        } finally {
          completedFocus++;
        }
      }
      case 'set_user_name': {
        nameSubmissions.push((args as Commands['set_user_name']).name);
        if (heldName) {
          heldName = false;
          await new Promise<void>((resolve) => {
            releaseName = resolve;
          });
        }
        // Stands in for the engine's validation of a session-only name.
        const { name } = args as Commands['set_user_name'];
        if (name && !/^[\p{L}' -]{1,40}$/u.test(name))
          throw new Error(
            'Use letters, spaces, apostrophes, or hyphens, up to 40 characters.',
          );
        return preview.command('set_user_name', { name });
      }
      case 'context_items':
        return [
          ...(await preview.contextItemsNow()),
          ...historyFixture.selectedContextItems(),
        ];
      case 'granola_status':
        return preview.granolaStatus();
      case 'connect_granola':
        return preview.connectGranola();
      case 'list_granola_notes':
        return preview.listGranolaNotes();
      case 'disconnect_granola':
        return preview.disconnectGranola();
      case 'suggest_granola_focus':
        return preview.suggestGranolaFocus();
      case 'pick_context_file':
        return preview.pickContextFile();
      case 'list_kept_meetings_for_context':
        return historyFixture.listForContext();
      case 'cancel_context_import':
        historyFixture.cancelPendingContext();
        return;
      case 'import_context_notes': {
        const { ids } = args as { ids: string[] };
        if (historyFixture.hasPendingContext()) {
          const { outcome, items } = historyFixture.importPendingContext(ids);
          const merged = [
            ...(await preview.contextItemsNow()),
            ...historyFixture.selectedContextItems(),
          ];
          const noteMap = new Map(
            processing.notes.map((note) => [
              `${note.provider}:${note.sourceId}`,
              note,
            ]),
          );
          for (const item of items) {
            noteMap.set(`${item.provider}:${item.sourceId}`, {
              provider: item.provider,
              sourceId: item.sourceId,
              revision: item.revision,
              title: item.title,
              sourceDate: item.sourceDate,
            });
          }
          processing = {
            ...processing,
            revision: processing.revision + 1,
            scopeRevision: processing.scopeRevision + 1,
            notes: [...noteMap.values()],
          };
          await emit('processing:changed', structuredClone(processing));
          await emit('context:changed', merged);
          return outcome;
        }
        const outcome = preview.importContextNotes(ids);
        await emit('context:changed', [
          ...(await preview.contextItemsNow()),
          ...historyFixture.selectedContextItems(),
        ]);
        return outcome;
      }
      case 'remove_context_from': {
        const removed =
          preview.removeAllContext() + historyFixture.removeAllHistoryContext();
        await emit('context:changed', [
          ...(await preview.contextItemsNow()),
          ...historyFixture.selectedContextItems(),
        ]);
        return removed;
      }
      case 'remove_context_item': {
        const target = args as Commands['remove_context_item'];
        if (target.provider === 'history') {
          historyFixture.removeHistoryContextItem(target.sourceId);
        } else {
          preview.command('remove_context_item', target);
        }
        await emit('context:changed', [
          ...(await preview.contextItemsNow()),
          ...historyFixture.selectedContextItems(),
        ]);
        return;
      }
      case 'live_status': {
        const stt = providerKeysFixture.providerKeysTest.provider();
        const provider = stt === 'elevenlabs' ? 'ElevenLabs' : 'Deepgram';
        const cue = providerKeysFixture.currentPreferences().cueProvider;
        const cueName = providerKeysFixture.providerName(cue);
        const keyStatus = providerKeysFixture.providerKeysTest.status();
        const sttState = keyStatus[stt]?.state ?? 'notSet';
        const cueState = keyStatus[cue]?.state ?? 'notSet';
        const available =
          liveAvailable ||
          (liveFromKeys && sttState === 'set' && cueState === 'set');
        let reason: string | null = null;
        if (!available) {
          if (liveFromKeys) {
            if (cueState === 'rejected') {
              reason = `${cueName} rejected your API key. Replace it in Settings to start a live session.`;
            } else if (cueState === 'unreadable') {
              reason = `Your ${cueName} key could not be read from your Mac's Keychain. Check it in Settings.`;
            } else if (cueState === 'notSet' && sttState === 'notSet') {
              reason = `Add your ${provider} (transcription) and ${cueName} (cues) API keys in Settings to start a live session.`;
            } else if (cueState === 'notSet') {
              reason = `Add your ${cueName} API key in Settings to start a live session.`;
            } else if (sttState === 'rejected') {
              reason = `${provider} rejected your API key. Replace it in Settings to start a live session.`;
            } else if (sttState === 'unreadable') {
              reason = `Your ${provider} key could not be read from your Mac's Keychain. Check it in Settings.`;
            } else {
              reason = `Add your ${provider} API key in Settings to start a live session.`;
            }
          } else {
            reason = 'This build has no live transcription.';
          }
        }
        const value: LiveStatus = available
          ? {
              available: true,
              reason: null,
              transcription: provider,
              // As the native side words it: what Start hears, named as the
              // processing review names it. Only when a test asks, so the
              // older wording checks stand.
              ...(new URLSearchParams(location.search).has('start-sources')
                ? {
                    audioSources:
                      new URLSearchParams(location.search).get('platform') ===
                      'windows'
                        ? 'your microphone and Windows system audio (all apps except TalkQTE)'
                        : 'your microphone and macOS system audio (all apps except TalkQTE)',
                  }
                : {}),
              cueProvider: cueName,
              ...(providerKeysFixture.currentPreferences().liveList
                ? { liveList: true }
                : {}),
            }
          : {
              available: false,
              reason,
            };
        return value;
      }
      case 'presence_settings':
        return presenceReply();
      case 'set_keep_running_in_menu_bar':
        presence.keepRunning = (args as { enabled: boolean }).enabled;
        return presenceReply();
      case 'set_open_at_login': {
        const on = (args as { enabled: boolean }).enabled;
        presence.openAtLogin = on
          ? presence.approval
            ? 'needsApproval'
            : 'on'
          : 'off';
        return presenceReply();
      }
      case 'open_login_items':
        presence.loginItemsOpened++;
        return;
      case 'settings_status':
        // A lab run always says it is one, as the native side does.
        return new URLSearchParams(location.search).has('lab')
          ? { ...savedSettings.status, saving: 'labRun' }
          : structuredClone(savedSettings.status);
      case 'panel_sizes':
        return structuredClone(savedSettings.panels);
      case 'set_panel_sizes':
        savedSettings.panels = structuredClone(
          (args as { panels: typeof savedSettings.panels }).panels,
        );
        savedSettings.panelWrites++;
        return structuredClone(savedSettings.panels);
      case 'reset_settings':
        savedSettings.resets++;
        delete savedSettings.status.unread;
        screenReadingFixture.reset();
        preparedFixture.clear();
        savedSettings.panels = { sidebarWidth: null, notesRatio: null };
        callPrompt = {
          enabled: savedSettings.status.saving !== 'labRun',
          autoStart: false,
          notFor: [],
        };
        updatesState.checkAtLaunch = true;
        calendarSettings = { enabled: false, status: 'off' };
        calendarAgendaFixture.reset();
        historyFixture.resetAfterSessionKeep();
        if (
          historyFixture.refreshAutoContext(
            session.focus,
            session.title || null,
            session.status,
            session.live,
          )
        ) {
          await emit('context:changed', [
            ...(await preview.contextItemsNow()),
            ...historyFixture.selectedContextItems(),
          ]);
        }
        await emitUpdates();
        return;
      case 'update_status':
        return structuredClone(currentUpdateStatus());
      case 'set_check_for_updates_at_launch': {
        if (updatesState.labRun) {
          throw new Error('Lab runs do not save update settings.');
        }
        const { enabled } = args as { enabled: boolean };
        updatesState.checkAtLaunch = enabled;
        const reply = currentUpdateStatus();
        await emitUpdates();
        return structuredClone(reply);
      }
      case 'check_for_updates': {
        if (updatesState.labRun) {
          throw new Error('Lab runs do not check for updates.');
        }
        if (!updatesState.configured) {
          throw new Error(
            'Automatic updates are not set up for this copy of TalkQTE yet.',
          );
        }
        if (currentUpdateHold() !== null) {
          throw new Error('Update paused until this session ends.');
        }
        updatesState.checks += 1;
        updatesState.phase = 'checking';
        updatesState.error = undefined;
        await emitUpdates();
        await new Promise((r) => setTimeout(r, 20));
        if (currentUpdateHold() !== null) {
          if (
            typeof updatesState.nextCheck === 'object' &&
            'available' in updatesState.nextCheck
          ) {
            updatesState.available = updatesState.nextCheck.available;
            updatesState.phase = 'deferred';
          }
          await emitUpdates();
          return structuredClone(currentUpdateStatus());
        }
        if (updatesState.nextCheck === 'upToDate') {
          updatesState.available = null;
          updatesState.phase = 'upToDate';
          updatesState.error = undefined;
        } else if ('available' in updatesState.nextCheck) {
          updatesState.available = updatesState.nextCheck.available;
          updatesState.phase = 'available';
          updatesState.error = undefined;
        } else {
          updatesState.phase = 'error';
          updatesState.error = updatesState.nextCheck.error;
          await emitUpdates();
          throw new Error(updatesState.nextCheck.error);
        }
        await emitUpdates();
        return structuredClone(currentUpdateStatus());
      }
      case 'download_and_install_update': {
        if (updatesState.labRun) {
          throw new Error('Lab runs do not install updates.');
        }
        if (!updatesState.configured) {
          throw new Error(
            'Automatic updates are not set up for this copy of TalkQTE yet.',
          );
        }
        if (currentUpdateHold() !== null) {
          throw new Error('Update paused until this session ends.');
        }
        if (!updatesState.available) {
          throw new Error('No update is ready to install.');
        }
        updatesState.phase = 'downloading';
        updatesState.downloadedBytes = 500;
        updatesState.totalBytes = 1000;
        updatesState.error = undefined;
        await emitUpdates();
        await new Promise((r) => setTimeout(r, 30));
        if (typeof updatesState.nextInstall === 'object') {
          updatesState.phase = 'error';
          updatesState.downloadedBytes = undefined;
          updatesState.totalBytes = undefined;
          updatesState.error = updatesState.nextInstall.error;
          await emitUpdates();
          throw new Error(updatesState.nextInstall.error);
        }
        if (currentUpdateHold() !== null) {
          updatesState.phase = 'deferred';
          updatesState.downloadedBytes = undefined;
          updatesState.totalBytes = undefined;
          await emitUpdates();
          throw new Error('Update paused until this session ends.');
        }
        updatesState.downloadedBytes = 1000;
        updatesState.phase = 'installing';
        await emitUpdates();
        await new Promise((r) => setTimeout(r, 20));
        updatesState.phase = 'restarting';
        updatesState.restarts += 1;
        await emitUpdates();
        return structuredClone(currentUpdateStatus());
      }
      case 'respond_to_end_prompt': {
        const { session: targetSession, action } =
          args as Commands['respond_to_end_prompt'];
        const res = historyFixture.respondToEndPrompt(
          action,
          targetSession,
          session,
          historySession,
        );
        await publish({ endPrompt: res.endPrompt ?? undefined });
        if (res.changed) await emit('meeting-history:changed');
        if (res.writeNotes) await emit('end-prompt:write-notes');
        if (res.openId) await historyFixture.emitOpenMeeting(res.openId);
        return;
      }
      case 'calendar_settings': {
        const os = new URLSearchParams(location.search).get('platform');
        if (os === 'windows' || os === 'linux') {
          return { enabled: false, status: 'unavailable' };
        }
        return structuredClone(calendarSettings);
      }
      case 'set_calendar_prompts': {
        const os = new URLSearchParams(location.search).get('platform');
        if (os === 'windows' || os === 'linux') {
          return {
            enabled: false,
            status: 'unavailable',
            error: 'Calendar prompts are not available on this platform yet.',
          };
        }
        const enabled = (args as { enabled: boolean }).enabled;
        const status = enabled ? calendarGrantResult : 'off';
        calendarSettings = {
          enabled,
          status,
        };
        calendarAgendaFixture.setPromptsEnabled(enabled);
        return structuredClone({
          ...calendarSettings,
          ...(enabled && status === 'off'
            ? {
                error:
                  'macOS did not give TalkQTE access to Calendar. In System Settings → Privacy & Security → Calendars, set TalkQTE to Full Access, then come back to TalkQTE.',
              }
            : {}),
        });
      }
      case 'open_calendar_settings':
        calendarSettingsOpened++;
        return;
      case 'respond_to_calendar_prompt':
        calendarPromptAnswers.push(structuredClone(args));
        return;
      case 'call_prompt_settings':
        return structuredClone(callPrompt);
      case 'set_call_prompt': {
        const update = args as { enabled?: boolean; autoStart?: boolean };
        callPrompt = {
          ...callPrompt,
          ...(typeof update.enabled === 'boolean'
            ? { enabled: update.enabled }
            : {}),
          ...(typeof update.autoStart === 'boolean'
            ? { autoStart: update.autoStart }
            : {}),
        };
        return structuredClone(callPrompt);
      }
      case 'turn_off_processing': {
        await sendProcessing({
          phase: 'off',
          approved: null,
          scopeRevision: processing.scopeRevision + 1,
        });
        await publish({ model: undefined, cue: null });
        return;
      }
      case 'clear_call_prompt_apps':
        callPrompt = { ...callPrompt, notFor: [] };
        return structuredClone(callPrompt);
      case 'respond_to_call_prompt':
        callPromptAnswers.push(structuredClone(args));
        return;
      case 'respond_to_call_end_prompt': {
        const { id, answer } = args as Commands['respond_to_call_end_prompt'];
        callEndPromptAnswers.push(structuredClone(args));
        if (session.callEndPrompt?.id !== id) return;
        await publish({ callEndPrompt: undefined });
        if (answer === 'stopAndSave') {
          await send({
            status: 'stopping',
            canStart: false,
            activity: 'quiet',
          });
          await send({
            status: 'off',
            canStart: true,
            activity: 'quiet',
          });
          await publish(
            { status: 'ended', cue: null, cuesPaused: false },
            true,
          );
        }
        return;
      }
      case 'start_live_session':
        if ((args as Commands['start_live_session'])?.checkOnly)
          return beginStart(undefined, true);
        liveStarts.push(structuredClone(args ?? null));
        await beginStart((args as { title?: string } | undefined)?.title);
        return;
      case 'resume_live_session':
        if (location.search.includes('damaged-deletions'))
          throw new Error(
            'TalkQTE cannot verify the deletion record, so it cannot safely resume this meeting. Start a new meeting instead.',
          );
        // Starts as Start does; the native side continues the meeting.
        if ((args as Commands['resume_live_session'])?.checkOnly)
          return beginStart(undefined, true);
        resumes.push(session.meetingTitle ?? null);
        await beginStart(session.meetingTitle ?? undefined, false, true);
        return;
      case 'return_to_notebook_home': {
        homeAnswers.push(
          (args as Commands['return_to_notebook_home'] | undefined)?.discard ??
            null,
        );
        if (
          session.live &&
          (session.status === 'running' || session.status === 'paused')
        ) {
          throw new Error(
            'Stop the live session before returning to Notebook home.',
          );
        }
        if (!session.live && session.status === 'ready') {
          return {
            notes: session.notes,
            focus: [...session.focus],
            sessionMode: session.sessionMode,
          };
        }
        preparedFixture.refuseIfAsked();
        historySession += 1;
        const copy = preparedFixture.resetToHome();
        historyFixture.clearEndPrompt();
        await publish({
          live: false,
          simulated: false,
          cuesPaused: false,
          autoStarted: false,
          status: 'ready',
          title: '',
          description: '',
          elapsedMs: 0,
          durationMs: 0,
          transcript: [],
          cue: null,
          notes: copy.notes,
          focus: copy.focus,
          meetingNotes: 'none',
          meetingTitle: undefined,
          sources: undefined,
          transcription: undefined,
          recording: undefined,
          endPrompt: undefined,
          callEndPrompt: undefined,
          speakerNames: undefined,
          keepMeeting: false,
          sessionMode: copy.sessionMode,
        });
        if (
          historyFixture.refreshAutoContext(copy.focus, null, 'ready', false)
        ) {
          await emit('context:changed', [
            ...(await preview.contextItemsNow()),
            ...historyFixture.selectedContextItems(),
          ]);
        }
        await preparedFixture.answered();
        return { ...copy, notice: homeNotice };
      }
      case 'stop_live_session':
        await send({ status: 'stopping', canStart: false, activity: 'quiet' });
        await endLivePublish();
        calendarAgendaFixture.setLiveRunning(false);
        return;
      case 'set_live_cues_paused':
        if (rejectCuePause) {
          rejectCuePause = false;
          throw new Error('Could not pause cues. Try again.');
        }
        await publish({
          cuesPaused: (args as { paused: boolean }).paused,
          cue: null,
        });
        return;
      case 'export_preview': {
        if (
          session.live &&
          (session.status === 'running' || session.status === 'paused')
        ) {
          pendingSessionExport = null;
          throw new Error('End the live session before exporting.');
        }
        const kept = meetingNotesFixture.keptNotes();
        // Stands in for the engine adding kept meeting notes after the notes.
        const notes = kept
          ? `${preview.exportPreview()}\n${kept}\n`
          : preview.exportPreview();
        if (!session.keepMeeting) {
          pendingSessionExport = notes;
          return notes;
        }
        const selection = (args as { selection?: ExportSelection } | undefined)
          ?.selection;
        const flat = (text: string) => text.trim().replace(/\s+/g, ' ');
        const includeCues = selection?.includeCues ?? true;
        const includeTranscript = selection?.includeTranscript ?? true;
        let out = notes;
        if (includeCues) {
          const allCues = session.shownCues ?? [];
          const cueSet = selection?.cueIndices
            ? new Set(selection.cueIndices)
            : null;
          const selectedCues = allCues.filter(
            (_, idx) => cueSet === null || cueSet.has(idx),
          );
          out += '\n## Cues shown\n\n';
          if (selectedCues.length === 0) {
            out += 'None.\n';
          } else {
            for (const cue of selectedCues) {
              const ev = cue.evidence.trim()
                ? ` (from: "${flat(cue.evidence)}")`
                : '';
              out += `- ${clockTime(cue.atMs)} · ${flat(cue.kind)}: ${flat(cue.question)}${ev}\n`;
            }
          }
        }
        if (includeTranscript) {
          const two = Boolean(
            session.sources?.microphone && session.sources.application,
          );
          const echoes = session.sources?.echoes ?? [];
          const combined: {
            atMs: number;
            speakerId?: number;
            speaker: string;
            text: string;
            echo?: boolean;
          }[] = [
            ...session.transcript
              .filter((line) => !line.partial)
              .map((line) => ({
                atMs: line.atMs,
                speakerId: line.speakerId,
                speaker: line.speaker,
                text: line.text,
              })),
            ...echoes.map((echo) => ({
              atMs: echo.atMs,
              speaker: echo.speaker,
              text: echo.text,
              echo: !echo.kept,
            })),
          ];
          combined.sort((a, b) => a.atMs - b.atMs);
          const lineSet = selection?.transcriptIndices
            ? new Set(selection.transcriptIndices)
            : null;
          const selectedLines = combined.filter(
            (_, idx) => lineSet === null || lineSet.has(idx),
          );
          out += '\n## Transcript\n\n';
          if (selectedLines.length === 0) {
            out += 'None.\n';
          } else {
            for (const line of selectedLines) {
              const label =
                two && line.echo
                  ? ' You (likely an echo of Them):'
                  : line.speakerId !== undefined
                    ? ` ${flat(
                        speakerLabel(
                          line.speakerId,
                          session.speakerNames,
                          session.speakerMerges,
                        ),
                      )}:`
                    : two && (line.speaker === 'You' || line.speaker === 'Them')
                      ? ` ${flat(line.speaker)}:`
                      : '';
              out += `- ${clockTime(line.atMs)}${label} ${flat(line.text)}\n`;
            }
          }
        }
        pendingSessionExport = out;
        return out;
      }
      case 'resolve_echo_line':
        echoAnswers.push(structuredClone(args));
        return;
      case 'mark_transcript_line': {
        const request = structuredClone(
          args,
        ) as Commands['mark_transcript_line'];
        markRequests.push(request);
        await markGate;
        if (markRefusal) {
          const message = markRefusal;
          markRefusal = '';
          throw message;
        }
        if (request.session !== session.session || session.status !== 'running')
          throw 'This meeting has changed. Open its transcript and try again.';
        const others = (session.markedLines ?? []).filter(
          (id) => id !== request.id,
        );
        const markedLines = request.marked ? [...others, request.id] : others;
        if (liveMarks({ ...session, markedLines }).length < markedLines.length)
          throw 'That line is no longer in this session.';
        await publish({ markedLines });
        return;
      }
      case 'speaker_name_suggestions':
        return speakerNamesFixture.list((args as { session: string }).session);
      case 'respond_speaker_name':
        return speakerNamesFixture.respond(
          args as Commands['respond_speaker_name'],
        );
      case 'rename_speaker': {
        if (rejectSpeakerRename) {
          rejectSpeakerRename = false;
          throw new Error('The speaker could not be renamed. Try again.');
        }
        const {
          session: expectedSession,
          speakerId,
          name,
        } = args as Commands['rename_speaker'];
        if (expectedSession !== session.session)
          throw new Error(
            'This meeting has changed. Open its transcript and try again.',
          );
        const normalized = name.trim().replace(/\s+/g, ' ');
        if ([...normalized].length > 80 || /[\p{Cc}]/u.test(name)) {
          throw new Error('Give the speaker a name of up to 80 characters.');
        }
        speakerNamesFixture.manual(speakerId);
        const fallback = `Speaker ${speakerId + 1}`;
        const nextNames = { ...(session.speakerNames ?? {}) };
        if (!normalized || normalized === fallback) {
          delete nextNames[speakerId];
        } else {
          nextNames[speakerId] = normalized;
        }
        const resolved = nextNames[speakerId] ?? fallback;
        await publish({
          speakerNames: nextNames,
          speakerNameRevision: (session.speakerNameRevision ?? 0) + 1,
          transcript: session.transcript.map((segment) =>
            segment.speakerId === speakerId
              ? { ...segment, speaker: resolved }
              : segment,
          ),
        });
        return;
      }
      case 'merge_speaker':
      case 'unmerge_speaker': {
        const {
          session: expectedSession,
          speakerId,
          intoSpeakerId,
        } = args as Commands['merge_speaker'];
        if (expectedSession !== session.session)
          throw new Error(
            'This meeting has changed. Open its transcript and try again.',
          );
        let next: Record<number, number>;
        if (command === 'merge_speaker') {
          next = previewMergeSpeakers(
            session.speakerMerges,
            speakerId,
            intoSpeakerId,
          );
        } else {
          if (session.speakerMerges?.[speakerId] === undefined)
            throw new Error('Those speakers can no longer be joined or split.');
          next = { ...session.speakerMerges };
          delete next[speakerId];
        }
        await publish({
          speakerMerges: Object.keys(next).length > 0 ? next : undefined,
        });
        return;
      }
      case 'set_keep_meeting':
        await publish({
          keepMeeting: (args as Commands['set_keep_meeting']).keep,
        });
        return;
      case 'export_markdown':
        if (pendingSessionExport !== null) {
          sessionExports.push(pendingSessionExport);
        }
        return true;
      case 'inspect_cue': {
        const { id } = args as Commands['inspect_cue'];
        if (session.cue?.id !== id)
          throw new Error('That question has already passed.');
        await publish({ cue: { ...session.cue, held: true } });
        return;
      }
      case 'respond_to_cue':
        if (session.cue?.id !== (args as Commands['respond_to_cue']).id)
          throw new Error('That question has already passed.');
        await publish({ cue: null });
        if (delayQuestionResponse) {
          delayQuestionResponse = false;
          await new Promise<void>((resolve) => {
            releaseQuestionResponse = resolve;
          });
        }
        return;
      case 'set_record_audio':
        // Saved and published as the native side does; nothing is captured.
        await publish({
          recordAudio: (args as Commands['set_record_audio']).enabled,
        });
        return;
      case 'update_notes':
      case 'save_notes':
        await heldNotes;
        if (command === 'update_notes')
          checkText((args as Commands['update_notes']).text);
        if (command === 'update_notes')
          preparedFixture.noteChanged(
            (args as { notes: string }).notes,
            !!(session && session.revision >= 1_000 && session.live),
          );
        emptied.notes = !(args as { notes: string }).notes.trim();
        if (session && session.revision >= 1_000) {
          session = { ...session, notes: (args as { notes: string }).notes };
        }
        return preview.command(
          command as keyof Commands,
          args as Commands[keyof Commands],
        );
      default:
        return preview.command(
          command as keyof Commands,
          args as Commands[keyof Commands],
        );
    }
  },
  { shouldMockEvents: true },
);

preview.connect((value) => {
  // Once this stand-in runs a session, the adapter's idle state must not
  // replace it; the app already ignores those older revisions.
  if (session && session.revision >= 1_000) {
    // Settings changed during the session still reach it.
    void publish({
      sensitivity: value.sensitivity,
      mentionCues: value.mentionCues,
      timeCheck: value.timeCheck,
      overlayEnabled: value.overlayEnabled,
      companionPosition: value.companionPosition,
      questionSize: value.questionSize,
      userName: value.userName,
      focus: value.focus,
    });
    return;
  }
  session = { ...value, text: 0 };
  void emit('session:changed', session);
  void emit('cue:changed', value);
});

declare global {
  interface Window {
    providerKeysTest: typeof providerKeysFixture.providerKeysTest;
    focusTest: {
      submissions: string[][];
      current: () => string[];
      completed: () => number;
      hold: () => void;
      release: () => void;
    };
    nameTest: {
      submissions: (string | null)[];
      current: () => string | null;
    };
    permissionTest: typeof permissionFixture;
    calendarTest: {
      settings: () => {
        enabled: boolean;
        status: 'off' | 'connected' | 'denied' | 'unavailable';
      };
      answers: () => unknown[];
      setGrantResult: (next: 'connected' | 'denied' | 'off') => void;
      setSettings: (next: {
        enabled: boolean;
        status: 'off' | 'connected' | 'denied' | 'unavailable';
      }) => void;
      settingsOpened: () => number;
      triggerStart: (title: string) => Promise<void>;
      agenda: typeof calendarAgendaFixture.testApi.agenda;
      agendaCalls: typeof calendarAgendaFixture.testApi.agendaCalls;
      setAgendaEvents: typeof calendarAgendaFixture.testApi.setAgendaEvents;
      setNextAgendaError: typeof calendarAgendaFixture.testApi.setNextAgendaError;
      emitAgenda: typeof calendarAgendaFixture.testApi.emitAgenda;
      emitRawAgenda: typeof calendarAgendaFixture.testApi.emitRawAgenda;
    };
    captureTest: {
      send: typeof sendProcessing;
      state: () => ProcessingSnapshot;
      targets: StopTarget[];
      stopSaves: boolean[];
      applicationAudio: unknown[];
      liveStarts: unknown[];
      resumes: (string | null)[];
      callPromptAnswers: unknown[];
      callEndPromptAnswers: unknown[];
      callPrompt: () => {
        enabled: boolean;
        autoStart: boolean;
        notFor: string[];
      };
      savedSettings: () => typeof savedSettings;
      presence: () => typeof presence;
      /** The menu bar's Start session…, as the native side relays it. */
      /** A session started without the notebook, as an automatic start is. */
      startElsewhere: () => Promise<void>;
      menuBarStart: () => Promise<void>;
      /** The menu bar's Stop session…: it only asks in the notebook. */
      menuBarStop: () => Promise<void>;
      /** The menu bar's call-starting switch. */
      menuBarOffer: (enabled: boolean) => Promise<void>;
      /** The companion's Start on an offer, as the native side relays it. */
      callPromptStart: (
        application: { name: string; bundleId: string } | null,
      ) => Promise<void>;
      /** Answer application_audio as a fictional host with this status. */
      host: (value: Partial<ApplicationAudioStatus>) => void;
      /** The host publishes a change, as when listing finishes. */
      hostChanged: (value: Partial<ApplicationAudioStatus>) => Promise<void>;
      refuseStart: (problem: string) => void;
      echoAnswers: unknown[];
      /** Every request to mark or unmark a line, in order. */
      markRequests: Commands['mark_transcript_line'][];
      /** Leaves requests to mark a line unanswered until released. */
      holdMarks: () => void;
      releaseMarks: () => void;
      /** Refuses the next request to mark a line, as Rust would. */
      refuseNextMark: (message: string) => void;
      releaseStart: () => void;
      holdStart: () => void;
      /** The window stops hearing status changes until released. */
      holdStatus: () => void;
      releaseStatus: () => Promise<void>;
      holdNotes: () => void;
      /** Saves refused because other text had opened. */
      refusedSaves: () => number;
      releaseNotes: () => void;
      failStart: (message: string) => void;
      holdStop: () => void;
      releaseStop: () => void;
      failStop: () => void;
      failSnapshot: () => void;
      holdDrain: () => void;
      holdName: () => void;
      holdPermission: () => void;
      releasePermission: () => void;
      releaseName: () => void;
      finishStop: typeof completeCaptureStop;
      resolveSnapshots: (value: ProcessingSnapshot) => void;
    };
    questionTest: {
      holdNextResponse: () => void;
      releaseResponse: () => void;
    };
    liveTest: {
      start: typeof startLive;
      /** The stand-in's current session, for assertions. */
      session: () => Snapshot;
      /** For each return home, whether it was a confirmed Discard. */
      homeAnswers: () => (boolean | null)[];
      /** What Rust adds to the next returns home. */
      setHomeNotice: (notice: string) => void;
      /** A fictional replay the app labels as simulated; captures nothing. */
      simulate: typeof simulate;
      say: typeof say;
      /** Lab recordings replay a whole session state at its own times. */
      publish: typeof publish;
      /** Changes the processing snapshot as the native side would. */
      setProcessing: typeof sendProcessing;
      setCue: (cue: Snapshot['cue']) => Promise<void>;
      setPreparedNotes: (
        preparedNotes: Snapshot['preparedNotes'],
      ) => Promise<void>;
      setQuestionSize: (size: Snapshot['questionSize']) => Promise<void>;
      /** A fictional live list, as Rust would keep it. */
      setLiveList: (liveList: LiveList | undefined) => Promise<void>;
      /** What each Turn off / Turn on live list asked for, in order. */
      listOffCalls: () => boolean[];
      /** The edge the native companion window keeps when it grows. */
      anchor: (edge: 'top' | 'bottom') => Promise<void>;
      putDown: () => Promise<void>;
      /** Whether the page has asked for the edge; it listens first. */
      edgeAsked: () => boolean;
      /** Whether the page's read of the edge is waiting for an answer. */
      edgePending: () => boolean;
      /** Answers a held read with this edge. */
      releaseEdge: (edge: 'top' | 'bottom') => void;
      setSourceSession: (sourceSession: boolean) => Promise<void>;
      rejectNextPause: () => void;
      transcriptHeight: () => number | null;
      transcriptHeightCalls: () => number[];
      exports: () => string[];
    };
    microphoneTest: {
      send: typeof send;
      calls: string[];
      setDefaultInputDevice: (name: string | null) => void;
      resolveSnapshot: (value: MicrophoneSnapshot) => void;
      rejectNextStop: () => void;
      holdNextStop: () => void;
      releaseStop: () => void;
    };
    dictationTest: {
      send: typeof sendDictation;
      deliverText: (target: DictationTarget, text: string) => Promise<void>;
      /** Words the provider returns while dictation is being stopped. */
      lastWords: (text: string) => void;
      holdStop: () => void;
      releaseStop: () => void;
      /** Starts the notebook only asked about, that were not refused. */
      startChecks: () => number;
      startedFrom: () => { notes: string; focus: string[] }[];
      state: () => DictationSnapshot;
      calls: () => { command: string; target?: DictationTarget }[];
      holdStart: () => void;
      rejectNextStart: (message: string) => void;
      rejectNextStop: (message: string) => void;
    };
    updatesTest: {
      state: () => typeof updatesState;
      setNextCheck: (
        next: 'upToDate' | { available: AvailableUpdate } | { error: string },
      ) => void;
      setNextInstall: (next: 'ok' | { error: string }) => void;
      setAvailable: (offer: AvailableUpdate | null) => Promise<void>;
    };
  }
}
window.permissionTest = permissionFixture;
window.providerKeysTest = providerKeysFixture.providerKeysTest;
window.calendarTest = {
  settings: () => structuredClone(calendarSettings),
  answers: () => structuredClone(calendarPromptAnswers),
  setGrantResult: (next) => {
    calendarGrantResult = next;
    calendarAgendaFixture.setGrant(next);
  },
  setSettings: (next) => {
    calendarSettings = structuredClone(next);
  },
  settingsOpened: () => calendarSettingsOpened,
  triggerStart: (title: string) => emit('calendar-prompt:start', { title }),
  ...calendarAgendaFixture.testApi,
};
window.captureTest = {
  presence: () => structuredClone(presence),
  startElsewhere: () => beginStart(),
  menuBarStart: () => emit('menu-bar:start-session'),
  menuBarStop: () => emit('menu-bar:stop-session'),
  menuBarOffer: (enabled: boolean) => {
    callPrompt = { ...callPrompt, enabled };
    return emit('call-prompt:settings', structuredClone(callPrompt));
  },
  savedSettings: () => structuredClone(savedSettings),
  send: sendProcessing,
  state: () => structuredClone(processing),
  targets: stopTargets,
  stopSaves,
  applicationAudio,
  liveStarts,
  resumes,
  callPromptAnswers,
  callEndPromptAnswers,
  callPrompt: () => structuredClone(callPrompt),
  callPromptStart: (application) => emit('call-prompt:start', application),
  host: (value) => {
    host = {
      revision: 1,
      phase: 'off',
      application: null,
      operation: null,
      choices: [],
      problem: null,
      scopeNotice:
        'Audio from all windows of this application may be included.',
      ...value,
    } as ApplicationAudioStatus;
  },
  hostChanged: async (value) => {
    await emit('application-audio:changed', hostUpdate(value));
  },
  refuseStart: (problem) => {
    hostRefusal = problem;
  },
  echoAnswers,
  markRequests,
  holdMarks: () => {
    markGate = new Promise((resolve) => {
      openMarkGate = resolve;
    });
  },
  releaseMarks: () => {
    openMarkGate?.();
    markGate = null;
  },
  refuseNextMark: (message) => {
    markRefusal = message;
  },
  holdStart: () => {
    heldStart = true;
  },
  releaseStart: () => releaseStart?.(),
  holdStatus: () => {
    heldStatus = true;
  },
  releaseStatus: async () => {
    heldStatus = false;
    await sendProcessing({});
  },
  refusedSaves: () => refusedSaves,
  holdNotes: () => {
    heldNotes = new Promise<void>((resolve) => {
      releaseNotes = resolve;
    });
  },
  releaseNotes: () => {
    heldNotes = undefined;
    releaseNotes?.();
  },
  failStart: (message) => {
    startFailure = message;
  },
  holdStop: () => {
    heldCaptureStop = true;
  },
  releaseStop: () => releaseCaptureStop?.(),
  failSnapshot: () => {
    failProcessingSnapshot = true;
  },
  failStop: () => {
    failCaptureStop = true;
  },
  holdDrain: () => {
    heldDrain = true;
  },
  holdName: () => {
    heldName = true;
  },
  releaseName: () => releaseName?.(),
  holdPermission: () => {
    heldPermission = true;
  },
  releasePermission: () => releasePermission?.(),
  finishStop: completeCaptureStop,
  resolveSnapshots: (value) => {
    delayProcessingSnapshot = false;
    initialProcessingSnapshots.splice(0).forEach((resolve) => resolve(value));
  },
};
window.questionTest = {
  holdNextResponse: () => {
    delayQuestionResponse = true;
  },
  releaseResponse: () => releaseQuestionResponse?.(),
};
window.focusTest = {
  submissions: focusSubmissions,
  current: () => session.focus,
  completed: () => completedFocus,
  hold: () => {
    heldFocus = true;
  },
  release: () => releaseFocus?.(),
};
window.nameTest = {
  submissions: nameSubmissions,
  current: () => session.userName,
};
screensFixture.connect(publish);
screenReadingFixture.connect(publish);
window.liveTest = {
  start: startLive,
  session: () => structuredClone(session),
  homeAnswers: () => [...homeAnswers],
  setHomeNotice: (notice) => {
    homeNotice = notice;
  },
  simulate,
  say,
  publish,
  setCue: (cue) => publish({ cue }),
  setPreparedNotes: (preparedNotes) => publish({ preparedNotes }),
  setQuestionSize: (questionSize) => publish({ questionSize }),
  setLiveList: (liveList) => publish({ liveList }),
  listOffCalls: () => [...listOffCalls],
  putDown: () => emit('companion:put-down', null),
  anchor: (edge) => {
    companionEdge = edge;
    return emit('companion:anchor', edge);
  },
  edgeAsked: () => edgeAsked,
  edgePending: () => !!releaseEdge,
  releaseEdge: (edge) => {
    releaseEdge?.(edge);
    releaseEdge = null;
  },
  // Development builds only: the cue snapshot marks a session fed by an
  // application alone.
  setSourceSession: (sourceSession: boolean) =>
    publish({ sourceSession } as Partial<Snapshot>),
  rejectNextPause: () => {
    rejectCuePause = true;
  },
  setProcessing: sendProcessing,
  transcriptHeight: () => companionTranscriptHeight,
  transcriptHeightCalls: () => [...transcriptHeightCalls],
  exports: () => [...sessionExports],
};
window.microphoneTest = {
  send,
  calls,
  setDefaultInputDevice: (name) => {
    defaultInputDevice = name;
  },
  resolveSnapshot: (value) => resolveSnapshot?.(value),
  rejectNextStop: () => {
    rejectStop = true;
  },
  holdNextStop: () => {
    delayStop = true;
  },
  releaseStop: () => releaseStop?.(),
};
window.dictationTest = {
  send: sendDictation,
  deliverText: sendDictated,
  lastWords: (text) => {
    dictationLastWords = text;
  },
  holdStop: () => {
    heldDictationStop = new Promise((resolve) => {
      releaseDictationStop = resolve;
    });
  },
  releaseStop: () => releaseDictationStop?.(),
  startChecks: () => startChecks,
  startedFrom: () => structuredClone(startedFrom),
  state: () => structuredClone(dictation),
  calls: () => structuredClone(dictationCalls),
  holdStart: () => {
    dictationHoldStart = true;
  },
  rejectNextStart: (message) => {
    dictationRejectStart = message;
  },
  rejectNextStop: (message) => {
    dictationRejectStop = message;
  },
};
window.updatesTest = {
  state: () => structuredClone(updatesState),
  setNextCheck: (next) => {
    updatesState.nextCheck = next;
  },
  setNextInstall: (next) => {
    updatesState.nextInstall = next;
  },
  setAvailable: async (offer) => {
    updatesState.available = offer;
    updatesState.phase = offer ? 'available' : 'idle';
    await emitUpdates();
  },
};
await import('../../src/main');

/** How much of each side of a card its clip covers, in CSS px: top, right,
 * bottom, left. Reads the computed `inset()` however the browser shortens
 * it, so a check can tell what is drawn at a moment of an animation. */
function cueInset(card: Element): [number, number, number, number] {
  const box = card.getBoundingClientRect();
  const found = getComputedStyle(card).clipPath.match(/inset\(([^)]*)\)/);
  if (!found) return [0, 0, 0, 0];
  const values = found[1].split(' round ')[0].trim().split(/\s+/);
  const [top, right = top, bottom = top, left = right] = values;
  const px = (value: string, across: number) =>
    value.endsWith('%')
      ? (parseFloat(value) / 100) * across
      : parseFloat(value);
  return [
    px(top, box.height),
    px(right, box.width),
    px(bottom, box.height),
    px(left, box.width),
  ];
}
declare global {
  interface Window {
    cueInset: typeof cueInset;
  }
}
window.cueInset = cueInset;
