import {
  Fragment,
  useCallback,
  useEffect,
  useLayoutEffect,
  useRef,
  useState,
  type MouseEvent as ReactMouseEvent,
} from 'react';
import { flushSync } from 'react-dom';
import {
  countTextMatches,
  splitHighlightMatches,
} from './lib/transcriptSearch';
import {
  ArrowDown,
  Search,
  ArrowDownToLine,
  ArrowLeft,
  ArrowUpRight,
  AudioLines,
  BookOpen,
  Calendar,
  ChevronRight,
  Cloud,
  CloudAlert,
  CloudOff,
  CloudUpload,
  Copy,
  CornerUpLeft,
  EyeOff,
  FileText,
  History,
  MessageCircle,
  CircleAlert,
  ListChecks,
  MessageSquareText,
  Mic,
  Minus,
  Pause,
  Play,
  RotateCcw,
  Settings,
  ShieldCheck,
  Square,
  X,
} from 'lucide-react';
import * as bridge from './lib/bridge';
import {
  clockTime,
  type ContextItem,
  type CueSnapshot,
  type LiveStatus,
  type Segment,
  type Snapshot,
  type GranolaStatus,
} from './lib/types';

import { CueCard, cueAnnouncement } from './components/Question';
import {
  DockNotesPeek,
  hasDockPreparedNotes,
} from './components/DockNotesPeek';
import {
  ProcessingControl,
  processingIssueText,
  processingIssueWord,
} from './components/ProcessingControl';
import { MicrophoneControl } from './components/MicrophoneControl';
import { CameraCheck } from './components/CameraCheck';
import { ContextNotes } from './components/ContextNotes';
import { isKeysStatus, ProviderKeys } from './components/ProviderKeys';
import { CueRequestSettings } from './components/CueRequestSettings';
import { useRecheckOnReturn } from './lib/useRecheckOnReturn';
import { PermissionCheck } from './components/PermissionCheck';
import { ScreenReadingSetting } from './components/ScreenReadingSetting';
import { useScreenReading } from './lib/screenReading';
import { MeetNamesCheck } from './components/MeetNamesCheck';
import { KeepMeetingChoice } from './components/KeepMeetingChoice';
import { copyMarkdownToClipboard } from './lib/copyMarkdown';
import { useTouchScreen } from './lib/touchScreen';
import { KeepInHistory, offersToKeep } from './components/KeepInHistory';
import {
  cannotSaveAfterStop,
  cannotSaveBeforeStart,
  cannotSaveWhileLive,
  preparedInMemory,
  unsavedFooter,
  useHistoryAvailability,
} from './lib/cannotSave';
import { RecoveryOffer } from './components/RecoveryOffer';
import { MeetingHistory } from './components/MeetingHistory';
import { NameSpeakers } from './components/NameSpeakers';
import { SpeakerChip } from './components/SpeakerChip';
import { speakerQuickLabels } from './lib/speakerQuickLabels';
import {
  mergedSpeaker,
  speakerLabel,
  speakerMergeOptions,
} from './lib/speakerMerges';
import {
  SpeakerNameSuggestion,
  useSpeakerNameSuggestions,
} from './components/SpeakerNameSuggestion';
import {
  formatTurnTime,
  groupTranscriptTurns,
  type GroupableLine,
} from './lib/transcriptTurns';
import { interleaveTranscriptCues } from './lib/transcriptCues';
import { TranscriptInlineCue } from './components/TranscriptInlineCue';
import { MeetingHistorySettings } from './components/MeetingHistorySettings';
import { CompanionStatusWords } from './components/CompanionStatusWords';
import { MeetingsForAiAppsSetting } from './components/MeetingsForAiAppsSetting';
import { IntegrationsSettingsSection } from './components/IntegrationsSettingsSection';
import { ImportedContextView } from './components/ImportedContextView';
import { useFollowUp } from './components/ActionFollowUp';
import { MeetingNotes } from './components/MeetingNotes';
import { SessionAsk } from './components/SessionAsk';
import {
  SelectedLinesAsk,
  type Leaving,
  type TranscriptRow,
} from './components/SelectedLinesAsk';
import { keepFocus } from './lib/keepFocus';
import {
  dropHeldPresses,
  dropSecondPress,
  dropSecondPresses,
  focusQuietly,
  settleAfterSession,
} from './lib/secondPress';
import { useFocusAfterBusy } from './lib/useFocusAfterBusy';
import { useLineTray } from './lib/lineTray';
import {
  focusLine,
  readPlace,
  restorePlace,
  type TranscriptPlace,
} from './lib/transcriptPlace';
import { MarkLine, useTranscriptMarks } from './components/TranscriptMarks';
import { transcriptLines, visibleTranscriptLine } from './lib/transcriptLines';
import { useSessionGlossary } from './components/SessionGlossary';
import { TranscriptEchoToggle } from './components/TranscriptEchoToggle';
import { TranscriptCatchUp } from './components/TranscriptCatchUp';
import { BuildVersion } from './components/BuildVersion';
import { openMeetingPanel } from './lib/meetingQa';
import { SessionMode } from './components/SessionMode';
import type { HistoryStatus } from './lib/meetingHistory';
import { leaveQuestion } from './lib/leaveSession';
import { failure, updateKeptSessionMeeting } from './lib/meetingHistory';
import { SessionLooseEndsChecklist } from './components/SessionLooseEndsChecklist';
import { WrapUp } from './components/WrapUp';
import { CalendarSeriesOffer } from './components/CalendarSeriesOffer';
import { useSavedMarks, useUntickedChecklist } from './lib/wrapUp';
import { commitmentChoice, questionChoice, useNextCall } from './lib/nextCall';
import {
  LiveReadingPosition,
  type ReadingPosition,
} from './components/LiveReadingPosition';
import {
  PanelDivider,
  boundWidth,
  useElementWidth,
} from './components/PanelDivider';
import { microphoneLabel, useMicrophone } from './lib/microphone';
import {
  appendDictatedText,
  dictationStatusLabel,
  useDictation,
  type DictationTarget,
} from './lib/dictation';
import { useCaptureControl } from './lib/useCaptureControl';
import { useTurnTimer } from './components/TurnTimer';
import { EndSessionControl } from './components/EndSessionControl';
import {
  keysStatus,
  transcriptionProvider,
  watchKeys,
  type KeyStoreKind,
  type KeysStatus,
  type TranscriptionProvider,
} from './lib/providerKeys';
import { Onboarding } from './components/Onboarding';
import {
  notMacos,
  platformName,
  thisDevice,
  usePlatform,
} from './lib/platform';
import { Diagnostics } from './components/Diagnostics';
import { listen } from '@tauri-apps/api/event';
import { CompanionTranscriptPeek } from './components/CompanionTranscriptPeek';
import { CompanionListPeek } from './components/CompanionListPeek';
import { LiveList } from './components/LiveList';
import { CallPrompt } from './components/CallPrompt';
import { CalendarPrompt } from './components/CalendarPrompt';
import { CallEndPrompt } from './components/CallEndPrompt';
import { EndPrompt } from './components/EndPrompt';
import { CallPromptSetting } from './components/CallPromptSetting';
import { UnsavedText, unsavedReason } from './components/UnsavedText';
import { CalendarSettings } from './components/CalendarSettings';
import {
  CalendarAgenda,
  LiveScheduleGlance,
} from './components/CalendarAgenda';
import {
  calendarAgenda,
  isCalendarAgendaSnapshot,
  openCalendarSettings,
  refreshCalendarAgenda,
  setCalendarAgenda,
  watchCalendarAgenda,
  type CalendarAgendaEvent,
  type CalendarAgendaSnapshot,
} from './lib/calendarAgenda';
import {
  cancelDirectCalendarConnect,
  connectDirectCalendar,
  directAccountWait,
  directEventRef,
  disconnectDirectCalendarAccount,
  formatDirectProviderName,
  isDirectOccurrenceKey,
  mergeAgendaEvents,
  refreshableDirectAccounts,
  openMeetingLink,
  readDirectCalendarStatus,
  selectDirectCalendars,
  shouldAcceptDirectCalendarStatus,
  syncDirectCalendarAccount,
  UNAVAILABLE_DIRECT_CALENDAR_STATUS,
  watchDirectCalendar,
  type DirectCalendarCursor,
  type DirectCalendarProvider,
  type DirectCalendarStatus,
  type MergedAgendaEvent,
} from './lib/directCalendar';
import { SavedSettings } from './components/SavedSettings';
import {
  preparedMeetingMarkers,
  openPreparedMeeting,
  type WorkingCopy,
} from './lib/preparedMeetings';
import { MenuBarSettings } from './components/MenuBarSettings';
import { UpdateSettings } from './components/UpdateSettings';
import { watchUpdates, type UpdateStatus } from './lib/updates';
import {
  SETTINGS_UNREAD,
  savedPanelSizes,
  savePanelSizes,
  settingsStatus,
  type SettingsStatus,
} from './lib/savedSettings';
import { useBodyEscape } from './lib/useBodyEscape';
import { useCompanionDrag, useSteadyCard } from './lib/companionDrag';
import {
  type EchoLine,
  applicationEndedText,
  callAudioOnly,
  CALL_AUDIO_ONLY_STATUS,
  microphoneUnavailableText,
  heardStatus,
  echoText,
  endedEchoText,
  sourcesHeading,
  transcribedWhere,
  transcriptionDropText,
  transcriptionLowText,
  transcriptionReconnectText,
  transcriptionStopText,
} from './lib/transcription';
import {
  microphoneNotCapturing,
  sourceOnlyApplication,
} from './lib/processing';

/** How the dock's list control names a list that is not running. */
const LIST_STATE_WORDS = {
  off: 'off for this session',
  paused: 'paused with cues',
  stopped: 'stopped',
} as const;

/** Native cancellation is an expected result, not a startup failure. */
const START_CANCELLED = 'Live session start was cancelled.';
/** A Start that reached its turn while other text was opening waits again. */
const START_WAITS = 'Other text is opening.';

const floating = new URLSearchParams(location.search).get('window') === 'cue';

function useSession<T extends CueSnapshot>() {
  const [state, setState] = useState<T | null>(null);
  const [error, setError] = useState('');
  const [busy, setBusy] = useState(false);
  useEffect(() => {
    let disposed = false;
    let stop: (() => void) | undefined;
    bridge
      .connect<T>(floating, (incoming) => {
        if (!disposed)
          setState((previous) =>
            !previous || incoming.revision >= previous.revision
              ? incoming
              : previous,
          );
      })
      .then((unsubscribe) => {
        if (disposed) unsubscribe();
        else stop = unsubscribe;
      })
      .catch((e: unknown) => {
        if (!disposed) setError(String(e));
      });
    return () => {
      disposed = true;
      stop?.();
    };
  }, []);
  const rememberFocus = useFocusAfterBusy(busy);
  async function run(work: () => Promise<unknown>) {
    rememberFocus();
    setBusy(true);
    setError('');
    try {
      await work();
    } catch (e) {
      setError(e instanceof Error ? e.message : String(e));
    } finally {
      setBusy(false);
    }
  }
  return { state, setState, error, setError, busy, run };
}

function FloatingQuestion() {
  const { state: latest, error, busy, run } = useSession<CueSnapshot>();
  const drag = useCompanionDrag();
  const state = useSteadyCard(latest, drag.held);
  const microphone = useMicrophone();
  const platform = usePlatform();
  // The bar sits on the window's edge that stays put, so a cue grows out of
  // it without the bar moving on screen: the bottom one for the default
  // bottom-right placement. The native side says which, before each move.
  const [edge, setEdge] = useState<'top' | 'bottom'>('top');
  const [transcriptHeight, setTranscriptHeight] = useState<number | null>(null);
  useEffect(() => {
    let disposed = false;
    let stop: (() => void) | undefined;
    bridge
      .watchAnchor(setEdge)
      .then((unlisten) => {
        if (disposed) unlisten();
        else stop = unlisten;
      })
      // If the page cannot listen at all, the bar stays on top.
      .catch(() => {});
    return () => {
      disposed = true;
      stop?.();
    };
  }, []);
  useEffect(() => {
    let disposed = false;
    let stop: (() => void) | undefined;
    bridge
      .watchTranscriptHeight((nextHeight) => {
        setTranscriptHeight(nextHeight);
      })
      .then((unlisten) => {
        if (disposed) unlisten();
        else stop = unlisten;
      })
      .catch(() => {});
    return () => {
      disposed = true;
      stop?.();
    };
  }, []);
  const mic = microphone.state;
  const live = !!state?.live && state.status === 'running';
  // Browser preview and tests only: a replay of a fictional conversation,
  // flagged by the tests' stand-in and never by the desktop engine.
  const simulated = !!state?.simulated && state.status === 'running';
  const microphoneControl =
    !live && (microphone.active || (!mic && !!microphone.error));
  const active =
    state?.overlayEnabled && (live || microphoneControl || simulated);
  // What the bar says about capture, in words: read by assistive technology
  // always, and shown whenever the glyph alone would not say it.
  const listening = mic?.status === 'listening';
  // A session fed by an application alone (macOS builds).
  const appAudio = live && !!state?.sourceSession && !listening;
  // A session fed by its call audio alone: the microphone never started.
  const callOnly = live && callAudioOnly(state?.sources) && !listening;
  // Capture is on and nothing about it is changing or wrong.
  const capturing =
    (listening || appAudio || callOnly) &&
    !(microphoneControl && microphone.stopPending);
  // Where lines and audio go is said whenever they may leave the device.
  // Paused cues send nothing, so they say only that they are paused.
  const modelProvider = state?.modelProvider ?? 'Claude';
  const modelLinked =
    !state?.cuesPaused && (state?.model === 'on' || state?.model === 'sending');
  // With cloud transcription, audio leaves the device while the session's
  // review holds, paused cues included; before that nothing is transcribed.
  const cloud = state?.transcription;
  const audioSent =
    !!cloud &&
    !cloud.stopped &&
    (!!cloud.audioApproved ||
      state?.model === 'on' ||
      state?.model === 'sending');
  const cloudNote = !cloud
    ? null
    : cloud.stopped
      ? 'transcription stopped'
      : audioSent
        ? null
        : 'not transcribing yet';
  // Why cues are not coming. Stopped on their own comes before a pause: a
  // person who presses Pause after an error still sees the error. Turned off
  // is what is left of an approved session without a model connection, which
  // the app then no longer names.
  const cuesStopped =
    live && state?.model === 'stopped' && !!state.modelIssue
      ? state.modelIssue
      : null;
  const cuesPausedHere = live && !!state?.cuesPaused && !cuesStopped;
  const cuesTurnedOff =
    live &&
    !state?.cuesPaused &&
    !cuesStopped &&
    (state?.model === 'stopped' ||
      (!state?.model && !!cloud?.audioApproved && !cloud.stopped));
  const statusText = !state
    ? ''
    : live
      ? mic?.status === 'listening'
        ? state.cuesPaused
          ? audioSent
            ? `Mic still on · audio to ${cloud.provider}`
            : 'Mic still on'
          : modelLinked
            ? audioSent
              ? `Mic on · to ${cloud.provider} and ${modelProvider}`
              : `Mic on · lines go to ${modelProvider}`
            : audioSent
              ? `Mic on · audio to ${cloud.provider}`
              : cloudNote
                ? `Mic on · ${cloudNote}`
                : 'Mic on'
        : callOnly
          ? CALL_AUDIO_ONLY_STATUS
          : state.sourceSession
            ? state.cuesPaused
              ? audioSent
                ? `App audio still on · audio to ${cloud.provider}`
                : 'App audio still on'
              : modelLinked
                ? audioSent
                  ? `App audio · to ${cloud.provider} and ${modelProvider}`
                  : `App audio · lines go to ${modelProvider}`
                : audioSent
                  ? `App audio · audio to ${cloud.provider}`
                  : cloudNote
                    ? `App audio · ${cloudNote}`
                    : 'App audio'
            : microphoneLabel(mic)
      : microphoneControl
        ? microphone.stopPending && mic?.status !== 'stopping'
          ? 'Stop requested…'
          : !mic
            ? 'Status unavailable'
            : microphoneLabel(mic)
        : // Only the tests' simulated session reaches here; it has no
          // capture glyph, so the words always show.
          'Simulated session · Fictional';
  // A dismissal made here removes the focused control. Once the companion's
  // other controls are enabled again, focus goes to the first of them, but
  // only if it was dropped; never from another control or application.
  const dismissedCueId = useRef<string | null>(null);
  const answeredCallEnd = useRef(false);
  const peekButtonRef = useRef<HTMLButtonElement>(null);
  const restorePeekFocus = useRef(false);
  const cueId = state?.cue?.id;
  const hasPreparedNotes =
    live &&
    (Boolean(state?.hasPreparedNotes) ||
      hasDockPreparedNotes(state?.preparedNotes ?? null));
  const showNotesPeek =
    Boolean(state?.notesPeekOpen) &&
    live &&
    hasDockPreparedNotes(state?.preparedNotes ?? null) &&
    !state?.callEndPrompt &&
    !!active;
  // The person's own recent lines, shown only while they open the peek.
  const showTranscriptPeek =
    Boolean(state?.transcriptPeekOpen) &&
    live &&
    !state?.callEndPrompt &&
    !!active;
  const transcriptCount = state?.transcriptCount ?? 0;
  const transcriptPeekButtonRef = useRef<HTMLButtonElement>(null);
  const restoreTranscriptPeekFocus = useRef(false);
  const setTranscriptPeek = (open: boolean, restoreFocus = false) => {
    restoreTranscriptPeekFocus.current = !open && restoreFocus;
    void run(() =>
      bridge.command('set_companion_transcript_peek', { open }).catch((err) => {
        if (!open && restoreFocus) restoreTranscriptPeekFocus.current = false;
        throw err;
      }),
    );
  };
  useEffect(() => {
    if (!restoreTranscriptPeekFocus.current || busy || showTranscriptPeek)
      return;
    restoreTranscriptPeekFocus.current = false;
    if (
      document.hasFocus() &&
      (!document.activeElement ||
        document.activeElement === document.body ||
        document.activeElement.closest('.companion-shell'))
    ) {
      transcriptPeekButtonRef.current?.focus();
    }
  }, [showTranscriptPeek, busy]);
  // The live list: a count of items added or changed since its peek was
  // last open, and the peek itself only while the person opens it.
  const listOn = live && Boolean(state?.listOn);
  // Off for this session, paused with cues, or stopped: the control says
  // so instead of a count. Absent (older snapshots) reads as on.
  const listState = state?.listState ?? 'on';
  const listQuiet = listState !== 'on';
  const listCount = listQuiet ? 0 : (state?.listCount ?? 0);
  const showListPeek =
    listOn &&
    Boolean(state?.listPeekOpen) &&
    !!state?.listPeek &&
    !state?.callEndPrompt &&
    !!active;
  const listPeekButtonRef = useRef<HTMLButtonElement>(null);
  const restoreListPeekFocus = useRef(false);
  const setListPeek = (open: boolean, restoreFocus = false, tall = false) => {
    restoreListPeekFocus.current = !open && restoreFocus;
    void run(() =>
      bridge
        .command('set_companion_list_peek', {
          open,
          ...(open && tall ? { tall: true } : {}),
        })
        .catch((err) => {
          if (!open && restoreFocus) restoreListPeekFocus.current = false;
          throw err;
        }),
    );
  };
  useEffect(() => {
    if (!restoreListPeekFocus.current || busy || showListPeek) return;
    restoreListPeekFocus.current = false;
    if (
      document.hasFocus() &&
      (!document.activeElement ||
        document.activeElement === document.body ||
        document.activeElement.closest('.companion-shell'))
    ) {
      listPeekButtonRef.current?.focus();
    }
  }, [showListPeek, busy]);
  const densePeekBar = live && (hasPreparedNotes || listOn);
  // Six controls (Pause, Prepared notes, Live list, Live transcript,
  // Transcript/Ask, Hide) need the narrower control width.
  const densestBar = live && hasPreparedNotes && listOn;
  // A word the bar shows for the cue state ("Off", "Limit", "Error", "Cues
  // off", "Mic only", "Live") or for capture that is not plain listening.
  // The recording dot stays whatever the bar shows; its word "Rec" gives way
  // to these, which the 320px bar has no room to show beside it whole.
  const cueWordShown = !!cuesStopped || cuesTurnedOff || cuesPausedHere;
  const startedWithCall =
    live &&
    !!state?.autoStarted &&
    !state.cuesPaused &&
    !cueWordShown &&
    mic?.status !== 'error';
  const statusWordShown =
    cueWordShown || microphoneControl || startedWithCall || !capturing;
  // Where five or six controls leave no room beside the glyphs, one word
  // stands under them, whole, and moves nothing. What is not captured comes
  // first, then the cue state, then "Screen", then "Live". A microphone that is
  // not heard while call audio carries on is said there in any bar.
  const cueWordUnder = densePeekBar && cueWordShown && capturing && !callOnly;
  const screenRead = live && state?.screenReading === 'reading';
  const liveWordUnder =
    densePeekBar && startedWithCall && capturing && !callOnly;
  const statusUnder = callOnly || (densePeekBar && !capturing);
  // The bar's glyphs in words, for a press on the status area: why cues
  // stopped first, then what is captured and where it goes, then the rest.
  // These are the words the tooltips and assistive technology already have.
  const statusWords = !state
    ? []
    : [
        cuesStopped
          ? processingIssueText(cuesStopped, modelProvider, state.modelLab)
          : cuesTurnedOff
            ? audioSent
              ? `Cues off: no lines go to ${modelProvider}; transcription continues.`
              : `Cues off: no lines go to ${modelProvider}.`
            : cuesPausedHere
              ? 'Cues off: you paused them.'
              : microphoneControl
                ? `Microphone only, no session: ${statusText}`
                : '',
        microphoneControl ? '' : statusText,
        startedWithCall
          ? 'Listening: the session started when the call began'
          : '',
        live && state.recordingAudio
          ? `Recording audio on ${thisDevice(platform)}`
          : '',
        live && state.screenReading === 'reading'
          ? 'Reading the meeting window on this Mac'
          : '',
      ].filter(Boolean);
  const statusWordsText = statusWords.join(' ');
  const [statusWordsShown, setStatusWordsShown] = useState(false);
  // A press on the status area is for a touch screen. With a mouse the area
  // and its glyphs stay the native drag region.
  const touch = useTouchScreen();
  const dragRegion = touch ? {} : { 'data-tauri-drag-region': true };
  // They go by themselves: after five seconds, or longer for more words.
  useEffect(() => {
    if (!statusWordsShown) return;
    const gone = window.setTimeout(
      () => setStatusWordsShown(false),
      Math.min(12_000, Math.max(5_000, statusWordsText.length * 70)),
    );
    return () => window.clearTimeout(gone);
  }, [statusWordsShown, statusWordsText]);
  const setNotesPeek = (open: boolean, restoreFocus = false) => {
    restorePeekFocus.current = !open && restoreFocus;
    void run(() =>
      bridge.command('set_companion_notes_peek', { open }).catch((err) => {
        if (!open && restoreFocus) restorePeekFocus.current = false;
        throw err;
      }),
    );
  };
  useEffect(() => {
    if (!restorePeekFocus.current || busy || showNotesPeek) return;
    restorePeekFocus.current = false;
    if (
      document.hasFocus() &&
      (!document.activeElement ||
        document.activeElement === document.body ||
        document.activeElement.closest('.companion-shell'))
    ) {
      peekButtonRef.current?.focus();
    }
  }, [showNotesPeek, busy]);
  const focusBar = () =>
    focusQuietly(
      document.querySelector<HTMLElement>(
        '.companion-bar .companion-control:not(:disabled)',
      ),
    );
  useEffect(() => {
    if (!dismissedCueId.current || busy) return;
    if (cueId === dismissedCueId.current) return;
    dismissedCueId.current = null;
    if (
      !cueId &&
      document.hasFocus() &&
      (!document.activeElement || document.activeElement === document.body)
    )
      focusBar();
  }, [busy, cueId]);
  // Keep going leaves with its card in the same way.
  const callEndId = state?.callEndPrompt?.id;
  useEffect(() => {
    if (!answeredCallEnd.current || busy) return;
    answeredCallEnd.current = false;
    if (
      callEndId === undefined &&
      document.hasFocus() &&
      (!document.activeElement || document.activeElement === document.body)
    )
      focusBar();
  }, [busy, callEndId]);
  // Escape closes the open peek, the list first, then the transcript, then
  // the prepared notes.
  const closeOpenPeek = (): boolean => {
    if (busy) return false;
    if (showListPeek) setListPeek(false, true);
    else if (showTranscriptPeek) setTranscriptPeek(false, true);
    else if (showNotesPeek) setNotesPeek(false, true);
    else return false;
    return true;
  };
  // macOS WebKit leaves focus on the body after a click on the pill or a
  // peek's own buttons, so the shell would never see Escape.
  useBodyEscape(
    showListPeek || showTranscriptPeek || showNotesPeek,
    closeOpenPeek,
  );
  return (
    <main className="floating-surface" aria-label="Meeting companion">
      {/* The window's title for heading navigation; the bar shows none. */}
      <h1 className="visually-hidden">TalkQTE companion</h1>
      {/* Pause's description, outside the bar so the bar reads as before. */}
      <p id="companion-session-help" hidden>
        Transcription continues until you stop the live session in the notebook.
      </p>
      <div
        className={`companion-shell${edge === 'bottom' ? ' is-bottom' : ''}${
          drag.held ? ' is-in-hand' : ''
        }`}
        // The whole companion is its own handle: the native window follows a
        // drag from any part that is not a control and does not scroll.
        onMouseDown={drag.onMouseDown}
        onKeyDown={(event) => {
          dropHeldPresses(event);
          if (event.key !== 'Escape' || event.defaultPrevented) return;
          if (statusWordsShown) {
            setStatusWordsShown(false);
            event.preventDefault();
          } else if (closeOpenPeek()) event.preventDefault();
        }}
        onClickCapture={(event) => {
          if (!drag.onClickCapture(event)) dropSecondPresses(event);
        }}
      >
        {active ? (
          <>
            <header
              className={`companion-bar${densePeekBar ? ' has-peek-dense' : ''}${
                densestBar ? ' has-six-controls' : ''
              }`}
              data-tauri-drag-region
              // The words cover the controls; the keyboard reaching one puts
              // the bar back.
              onFocus={(event) => {
                if (
                  !event.target.closest(
                    '.companion-status-press, .companion-status-words',
                  )
                )
                  setStatusWordsShown(false);
              }}
            >
              <div
                className={`companion-status${
                  live && state.recordingAudio ? ' is-recording' : ''
                }`}
                // On a touch screen the status area takes a press: its
                // glyphs' words show in the bar for a few seconds, and a press
                // that travels still picks the companion up. With a mouse it
                // is the native drag region it always was, and a click on it
                // does nothing.
                {...(touch
                  ? {
                      'data-drags': true,
                      onClick: () => setStatusWordsShown((shown) => !shown),
                    }
                  : dragRegion)}
              >
                {/* What is being captured, as a glyph with a dot while it
                    is on. Nothing here when nothing is captured. */}
                {(listening || appAudio || live || microphoneControl) && (
                  <span
                    className={`companion-capture${
                      (listening && mic?.activity === 'active') ||
                      appAudio ||
                      callOnly
                        ? ' is-on'
                        : ''
                    }`}
                    title={statusText}
                    {...dragRegion}
                  >
                    {appAudio || callOnly ? (
                      <AudioLines size={16} aria-hidden="true" />
                    ) : (
                      <Mic size={16} aria-hidden="true" />
                    )}
                    {(listening || appAudio || callOnly) && (
                      <span
                        className={`status-dot ${
                          listening ? (mic?.activity ?? 'quiet') : 'active'
                        }`}
                        {...dragRegion}
                        role="img"
                        aria-label={
                          appAudio
                            ? 'Application audio on'
                            : callOnly
                              ? 'Call audio on'
                              : mic?.activity === 'active'
                                ? 'Signal detected'
                                : 'Quiet input'
                        }
                      />
                    )}
                  </span>
                )}
                {/* The session's audio is kept on this Mac: always said. */}
                {live && state.recordingAudio && (
                  <span
                    className="companion-recording"
                    title={`Recording audio on ${thisDevice(platform)}`}
                    {...dragRegion}
                  >
                    <span
                      className="status-dot is-recording"
                      role="img"
                      aria-label={`Recording audio on ${thisDevice(platform)}`}
                      {...dragRegion}
                    />
                    {/* The dot is the signal and never leaves while the
                        session records; the word is only shown when no
                        cue-state word needs the room. */}
                    {!statusWordShown && (
                      <strong
                        className="companion-title companion-recording-label"
                        aria-hidden="true"
                        {...dragRegion}
                      >
                        Rec
                      </strong>
                    )}
                  </span>
                )}
                {/* Conversation lines may leave the device while this
                    shows; the arrow means a request is on its way. */}
                {/* Cues that stopped on their own (an error or a provider
                    rate limit) show a cloud with an alert in signal
                    white and one short word, so they are told apart at a
                    glance from cues the person paused or turned off. The
                    glyph says it where the bar has no room for words; the
                    full reason is in the title and the accessible name.
                    Transcription goes on either way. */}
                {(cuesStopped || cuesTurnedOff) && (
                  // The state keeps a glyph, so it is still shown when the
                  // bar has no room for its words.
                  <span
                    className={
                      cuesStopped
                        ? 'companion-capture is-issue'
                        : 'companion-capture'
                    }
                    aria-hidden="true"
                    {...dragRegion}
                  >
                    {cuesStopped ? (
                      <CloudAlert size={16} />
                    ) : (
                      <CloudOff size={16} />
                    )}
                  </span>
                )}
                {(cuesStopped || cuesTurnedOff) &&
                  (cuesStopped ? (
                    <strong
                      className={`companion-title${cueWordUnder ? ' is-under-glyphs' : ''}`}
                      title={processingIssueText(
                        cuesStopped,
                        modelProvider,
                        state.modelLab,
                      )}
                      {...dragRegion}
                    >
                      <span aria-hidden="true">
                        {processingIssueWord(cuesStopped)}
                      </span>
                      <span className="visually-hidden">
                        {processingIssueText(
                          cuesStopped,
                          modelProvider,
                          state.modelLab,
                        )}
                      </span>
                    </strong>
                  ) : (
                    <strong
                      className={`companion-title${cueWordUnder ? ' is-under-glyphs' : ''}`}
                      title={
                        audioSent
                          ? `Cues off: no lines go to ${modelProvider}; transcription continues.`
                          : `Cues off: no lines go to ${modelProvider}.`
                      }
                      {...dragRegion}
                    >
                      {/* The crossed cloud says "cues" for the eye, so one
                          word fits beside it on the 320px bar, where "Cues
                          off" was cut to "Cues…". */}
                      <span aria-hidden="true">Off</span>
                      <span className="visually-hidden">
                        {audioSent
                          ? `Cues off: no lines go to ${modelProvider}; transcription continues.`
                          : `Cues off: no lines go to ${modelProvider}.`}
                      </span>
                    </strong>
                  ))}
                {modelLinked && (
                  <span
                    className={`companion-capture is-on`}
                    title={
                      state.model === 'sending'
                        ? `Sending recent lines to ${modelProvider}`
                        : `Model cues on: recent lines go to ${modelProvider}`
                    }
                    role="img"
                    aria-label={
                      state.model === 'sending'
                        ? `Sending recent lines to ${modelProvider}`
                        : `Model cues on: recent lines go to ${modelProvider}`
                    }
                    {...dragRegion}
                  >
                    {state.model === 'sending' ? (
                      <CloudUpload size={16} aria-hidden="true" />
                    ) : (
                      <Cloud size={16} aria-hidden="true" />
                    )}
                  </span>
                )}
                {(microphoneControl || cuesPausedHere) && (
                  <strong
                    className={`companion-title${cueWordUnder ? ' is-under-glyphs' : ''}`}
                    {...dragRegion}
                  >
                    {microphoneControl ? 'Mic only' : 'Cues off'}
                  </strong>
                )}
                {startedWithCall && (
                  <strong
                    className={`companion-title companion-listening${liveWordUnder ? (screenRead ? ' visually-hidden' : ' is-under-glyphs') : ''}`}
                    title="Listening: the session started when the call began"
                    {...dragRegion}
                  >
                    {/* The microphone and its dot already say capture is
                          on; one short word says the session is live, so it
                          fits beside the cloud on the 320px bar, where
                          "Listening" was cut to "Liste…". */}
                    <span aria-hidden="true">Live</span>
                    <span className="visually-hidden">
                      Listening: the session started when the call began
                    </span>
                  </strong>
                )}
                {/* A quiet word under the glyphs: it takes no room from them,
                    and nothing moves when it comes or goes. It gives way to
                    a word there that matters more. */}
                {screenRead && (
                  <span
                    className={
                      cueWordUnder || statusUnder
                        ? 'visually-hidden'
                        : 'companion-screen'
                    }
                    title="Reading the meeting window on this Mac"
                    {...dragRegion}
                  >
                    <span aria-hidden="true">Screen</span>
                    <span className="visually-hidden">
                      Reading the meeting window on this Mac
                    </span>
                  </span>
                )}
                {/* Always there for assistive technology. While capture is
                    on and well the glyph and its dot say it for the eye;
                    any other state is spelled out, and so is a microphone
                    that is not heard beside the call audio. */}
                <span
                  role="status"
                  className={
                    statusUnder
                      ? 'is-under-glyphs'
                      : capturing
                        ? 'visually-hidden'
                        : undefined
                  }
                  title={callOnly ? statusText : undefined}
                  {...dragRegion}
                >
                  {callOnly ||
                  (live && densePeekBar && statusText === 'Unavailable') ? (
                    // About 50px: the short words fit whole there, and say
                    // what is missing. Call audio may carry on without it.
                    <>
                      <span aria-hidden="true">No mic</span>
                      <span className="visually-hidden">{statusText}</span>
                    </>
                  ) : (
                    statusText
                  )}
                </span>
                {/* For the keyboard and assistive technology, with a mouse or
                    on a touch screen. A pointer goes through it to the
                    glyphs, so their tooltips stay. */}
                <button
                  type="button"
                  className="companion-status-press"
                  aria-label="Status in words"
                  aria-expanded={statusWordsShown}
                  aria-controls={
                    statusWordsShown ? 'companion-status-words' : undefined
                  }
                  onClick={(event) => {
                    event.stopPropagation();
                    setStatusWordsShown((shown) => !shown);
                  }}
                />
              </div>
              {statusWordsShown && (
                <CompanionStatusWords
                  words={statusWords}
                  onPress={() => setStatusWordsShown(false)}
                />
              )}
              {live ? (
                <>
                  <button
                    type="button"
                    className="companion-control"
                    aria-label={state.cuesPaused ? 'Resume cues' : 'Pause cues'}
                    title={
                      state.cuesPaused
                        ? 'Resume cues'
                        : state.sourceSession && mic?.status !== 'listening'
                          ? 'Pause cues; application audio and transcript continue'
                          : callOnly
                            ? 'Pause cues; call audio and transcript continue'
                            : 'Pause cues; microphone and transcript continue'
                    }
                    aria-describedby="companion-session-help"
                    disabled={busy}
                    onClick={() =>
                      void run(() =>
                        bridge.command('set_live_cues_paused', {
                          paused: !state.cuesPaused,
                        }),
                      )
                    }
                  >
                    {state.cuesPaused ? (
                      <Play size={14} fill="currentColor" aria-hidden="true" />
                    ) : (
                      <Pause size={16} aria-hidden="true" />
                    )}
                  </button>
                  {/* Only end prompts offer Stop & save in the companion.
                      The notebook has the general Stop control. */}
                </>
              ) : microphoneControl ? (
                <button
                  type="button"
                  className="companion-control"
                  aria-label="Stop microphone"
                  title="Stop microphone"
                  data-stops
                  disabled={
                    microphone.busy ||
                    mic?.status === 'stopping' ||
                    (mic?.status === 'error' && !mic.canStart)
                  }
                  onClick={() => void microphone.stop()}
                >
                  <Square size={14} aria-hidden="true" />
                </button>
              ) : null}
              {hasPreparedNotes && (
                <button
                  ref={peekButtonRef}
                  type="button"
                  className={`companion-control${
                    showNotesPeek ? ' is-active' : ''
                  }`}
                  aria-label="Prepared notes"
                  aria-expanded={showNotesPeek}
                  aria-controls={showNotesPeek ? 'dock-notes-peek' : undefined}
                  title={
                    showNotesPeek
                      ? 'Close prepared notes'
                      : 'Peek prepared notes (local only; never sent to providers)'
                  }
                  disabled={busy}
                  onClick={() => setNotesPeek(!showNotesPeek, showNotesPeek)}
                >
                  <FileText size={16} aria-hidden="true" />
                </button>
              )}
              {listOn && (
                <button
                  ref={listPeekButtonRef}
                  type="button"
                  className={`companion-control companion-transcript-toggle companion-list-toggle${
                    listCount > 0 ? ' has-lines' : ''
                  }${listQuiet ? ' is-quiet' : ''}${showListPeek ? ' is-active' : ''}`}
                  data-list-state={listState}
                  // The name carries the count as the pill shows it ("9+"),
                  // so a spoken "click 9+" finds it; the exact count is in
                  // the title, read as its description.
                  aria-label={
                    listQuiet
                      ? `Live list, ${LIST_STATE_WORDS[listState]}`
                      : listCount > 0
                        ? `Live list, ${listCount > 9 ? '9+' : listCount} new ${listCount === 1 ? 'item' : 'items'}`
                        : 'Live list'
                  }
                  aria-expanded={showListPeek}
                  aria-controls={
                    showListPeek ? 'companion-list-peek' : undefined
                  }
                  title={
                    showListPeek
                      ? 'Close live list'
                      : listState === 'stopped'
                        ? `Live list stopped: ${state.listStopReason ?? 'the provider did not answer.'} Show the list`
                        : listState === 'off'
                          ? 'Live list off for this session; cues carry on. Show the list'
                          : listState === 'paused'
                            ? 'Live list paused while cues are off. Show the list'
                            : listCount > 0
                              ? `Live list: ${listCount} new or changed. Show the list`
                              : 'Show the live list'
                  }
                  disabled={busy}
                  onClick={() => setListPeek(!showListPeek, showListPeek)}
                >
                  <ListChecks size={16} aria-hidden="true" />
                  {listQuiet && (
                    <span className="companion-list-state" aria-hidden="true">
                      {listState === 'paused' ? (
                        <Pause size={8} strokeWidth={3} />
                      ) : listState === 'stopped' ? (
                        <CircleAlert size={9} strokeWidth={2.5} />
                      ) : (
                        <Minus size={9} strokeWidth={3} />
                      )}
                    </span>
                  )}
                  {listCount > 0 && (
                    <span
                      className="companion-transcript-count"
                      aria-hidden="true"
                    >
                      {listCount > 9 ? '9+' : listCount}
                    </span>
                  )}
                </button>
              )}
              {live && (
                <button
                  ref={transcriptPeekButtonRef}
                  type="button"
                  className={`companion-control companion-transcript-toggle${
                    transcriptCount > 0 ? ' has-lines' : ''
                  }${showTranscriptPeek ? ' is-active' : ''}`}
                  // The name carries the count the pill shows ("0", "99+");
                  // the title still says when nothing is transcribed yet.
                  aria-label={`Live transcript, ${
                    transcriptCount > 99 ? '99+' : transcriptCount
                  } ${transcriptCount === 1 ? 'line' : 'lines'}`}
                  aria-expanded={showTranscriptPeek}
                  aria-controls={
                    showTranscriptPeek ? 'companion-transcript-peek' : undefined
                  }
                  title={
                    showTranscriptPeek
                      ? 'Close live transcript'
                      : state.transcription?.stopped
                        ? 'Transcription stopped. Show the latest lines'
                        : transcriptCount > 0
                          ? `Transcribing: ${transcriptCount} ${transcriptCount === 1 ? 'line' : 'lines'} so far. Show the latest lines`
                          : 'Nothing transcribed yet. Show live transcript'
                  }
                  disabled={busy}
                  onClick={() =>
                    setTranscriptPeek(!showTranscriptPeek, showTranscriptPeek)
                  }
                >
                  <MessageSquareText size={16} aria-hidden="true" />
                  {/* Visible without opening anything: lines are arriving. */}
                  <span
                    className="companion-transcript-count"
                    aria-hidden="true"
                  >
                    {transcriptCount > 99 ? '99+' : transcriptCount}
                  </span>
                </button>
              )}
              {/* With Stop off the bar, the notebook is where a session
                  ends; this keeps it one click away. */}
              {state?.live && (
                <button
                  type="button"
                  className="companion-control"
                  aria-label="Transcript and Ask"
                  title="Open the notebook: transcript, Ask, and Stop live session"
                  disabled={busy}
                  onClick={() => void run(() => openMeetingPanel('transcript'))}
                >
                  <BookOpen size={16} aria-hidden="true" />
                </button>
              )}
              <button
                type="button"
                className="companion-control"
                aria-label="Hide companion"
                title="Hide companion"
                disabled={busy}
                onClick={() =>
                  void run(() =>
                    bridge.command('set_overlay', { enabled: false }),
                  )
                }
              >
                <EyeOff size={16} aria-hidden="true" />
              </button>
            </header>
            {state &&
              (state.callEndPrompt ? (
                <CallEndPrompt
                  prompt={state.callEndPrompt}
                  busy={busy}
                  large={state.questionSize === 'large'}
                  onAnswer={(answer) => {
                    answeredCallEnd.current = answer === 'keepRecording';
                    void run(() =>
                      bridge.command('respond_to_call_end_prompt', {
                        id: state.callEndPrompt!.id,
                        answer,
                      }),
                    );
                  }}
                />
              ) : showListPeek && state.listPeek ? (
                <CompanionListPeek
                  peek={state.listPeek}
                  size={state.questionSize}
                  tall={!!state.listPeekTall}
                  hasLiveCue={!!state.cue}
                  onClose={() => setListPeek(false, true)}
                  onToggleTall={() =>
                    setListPeek(true, false, !state.listPeekTall)
                  }
                  onShowLiveCue={() => setListPeek(false, true)}
                  onOpenNotebook={() =>
                    void run(() => openMeetingPanel('transcript'))
                  }
                />
              ) : showTranscriptPeek ? (
                <CompanionTranscriptPeek
                  lines={state.transcriptPeek ?? []}
                  size={state.questionSize}
                  edge={edge}
                  height={
                    transcriptHeight ??
                    (state.questionSize === 'large'
                      ? 276
                      : bridge.TRANSCRIPT_PEEK_MIN_HEIGHT)
                  }
                  transcriptionStopped={!!state.transcription?.stopped}
                  hasLiveCue={!!state.cue}
                  onClose={() => setTranscriptPeek(false, true)}
                  onShowLiveCue={() => setTranscriptPeek(false, true)}
                  onOpenNotebook={() =>
                    void run(() => openMeetingPanel('transcript'))
                  }
                  onChangeHeight={(nextHeight) => {
                    void bridge
                      .setCompanionTranscriptHeight(nextHeight)
                      .then((applied) => {
                        if (
                          typeof applied === 'number' &&
                          Number.isFinite(applied)
                        ) {
                          setTranscriptHeight(applied);
                        }
                      })
                      .catch(() => {});
                  }}
                />
              ) : showNotesPeek && state.preparedNotes ? (
                <DockNotesPeek
                  preparedNotes={state.preparedNotes}
                  size={state.questionSize}
                  hasLiveCue={!!state.cue}
                  onClose={() => setNotesPeek(false, true)}
                  onShowLiveCue={() => setNotesPeek(false, true)}
                />
              ) : (
                <CueCard
                  cue={state.cue}
                  size={state.questionSize}
                  announce={false}
                  compact
                  busy={busy}
                  onHold={() =>
                    void run(() =>
                      bridge.command('inspect_cue', { id: state.cue!.id }),
                    )
                  }
                  onDismiss={() => {
                    const id = state.cue!.id;
                    dismissedCueId.current = id;
                    void run(() =>
                      bridge
                        .command('respond_to_cue', {
                          id,
                          response: 'dismiss',
                        })
                        .catch((err) => {
                          if (dismissedCueId.current === id) {
                            dismissedCueId.current = null;
                          }
                          throw err;
                        }),
                    );
                  }}
                />
              ))}
          </>
        ) : state?.endPrompt && state.overlayEnabled ? (
          <EndPrompt
            prompt={state.endPrompt}
            busy={busy}
            large={state.questionSize === 'large'}
            onAction={(action) =>
              void run(() =>
                bridge.command('respond_to_end_prompt', {
                  session: state.endPrompt!.session,
                  action,
                }),
              )
            }
          />
        ) : state?.callPrompt && state.overlayEnabled ? (
          <CallPrompt
            offer={state.callPrompt}
            busy={busy}
            large={state.questionSize === 'large'}
            onAnswer={(answer) =>
              void run(() =>
                bridge.command('respond_to_call_prompt', {
                  id: state.callPrompt!.id,
                  answer,
                }),
              )
            }
          />
        ) : state?.calendarPrompt && state.overlayEnabled ? (
          <CalendarPrompt
            offer={state.calendarPrompt}
            busy={busy}
            large={state.questionSize === 'large'}
            onAnswer={(answer) =>
              void run(() =>
                bridge.command('respond_to_calendar_prompt', {
                  id: state.calendarPrompt!.id,
                  answer,
                }),
              )
            }
          />
        ) : (
          <p className="floating-empty">
            {state?.overlayEnabled === false
              ? 'Companion hidden. Show it again in Settings.'
              : 'Start a live session in your notebook, or check your microphone in Settings.'}
          </p>
        )}
        {(error || microphone.error) && (
          <p role="alert" className="floating-error">
            {error || microphone.error}
          </p>
        )}
      </div>
    </main>
  );
}

/** Whether a saved meeting carries the same title as a calendar meeting:
 * case, spacing and punctuation aside. */
function sameMeetingTitle(a: string, b: string) {
  const norm = (text: string) =>
    text
      .toLocaleLowerCase()
      .replace(/[^\p{L}\p{N}]+/gu, ' ')
      .trim();
  return norm(a) !== '' && norm(a) === norm(b);
}

/** Opens Prior context, where earlier meetings are reviewed before any of
 * their notes can be sent. */
function reviewPriorContext() {
  const details = document.querySelector<HTMLDetailsElement>(
    'section.context-panel details.context-disclosure',
  );
  if (!details) return;
  details.open = true;
  const summary = details.querySelector('summary');
  summary?.scrollIntoView({ block: 'nearest' });
  summary?.focus();
}

/** The Home agenda meeting being prepared. */
interface PreparedCalendarEvent {
  occurrenceKey: string;
  title: string;
  sourceLabel?: string;
  startEpochS: number;
  endEpochS: number;
}

/** Concise one-line start/resume summary shown in the Ended session header. */
function endedStartSummary(
  liveStatus: LiveStatus | null,
  canResume: boolean,
  savedMeeting: boolean,
): string | null {
  if (!liveStatus?.available) return null;
  const sourceLabel = 'session audio';
  const stt = liveStatus.transcription;
  const cueProvider = liveStatus.cueProvider;
  const target =
    stt && cueProvider
      ? `${sourceLabel} to ${stt} and lines to ${cueProvider}`
      : stt
        ? `${sourceLabel} to ${stt}`
        : cueProvider
          ? `recent lines to ${cueProvider}`
          : sourceLabel;
  return canResume
    ? savedMeeting
      ? `Resume adds to this saved meeting; new sessions send ${target}.`
      : `Resume continues this meeting in memory; new sessions send ${target}.`
    : `New sessions send ${target}.`;
}

/** Names data and selected destinations without guessing the next input plan. */
function startDisclosure(liveStatus: LiveStatus | null): string | null {
  if (!liveStatus?.available) return null;
  const stt = liveStatus.transcription;
  const cueProvider = liveStatus.cueProvider;
  // Names the sources in the processing review's words, as the review is
  // not shown when an own-key session approves its cues at Start.
  const audio = liveStatus.audioSources ?? 'session audio';
  if (stt && cueProvider)
    return `Start sends ${audio} to ${stt}; recent lines to ${cueProvider}.`;
  if (stt) return `Start sends ${audio} to ${stt}.`;
  if (cueProvider) return `Start sends recent lines to ${cueProvider}.`;
  return 'Start begins session capture.';
}

function keyStorePhrase(kind: KeyStoreKind | undefined): string {
  if (kind === 'credentialManager') return 'Windows Credential Manager';
  if (kind === 'secretService') return 'the keyring';
  return 'the Keychain';
}

/**
 * Plain status shown under Settings -> Providers & keys -> Live transcription.
 * Checks the selected transcription provider's key state directly so a stale
 * or simulated `liveStatus.available` flag never reports "Ready." when that
 * key is missing, rejected, or unreadable.
 */
function liveTranscriptionStatusText(
  desktop: boolean,
  liveStatus: LiveStatus | null,
  sttProvider: TranscriptionProvider,
  keys: KeysStatus | null,
): string {
  if (!liveStatus) return 'Checking…';
  if (!liveStatus.available) {
    // The reason is worded for the notebook; here the keys are just above.
    return (
      liveStatus.reason?.replace(' in Settings', ' above') ??
      'Live transcription is unavailable.'
    );
  }
  if (desktop && keys) {
    const sttName = sttProvider === 'elevenlabs' ? 'ElevenLabs' : 'Deepgram';
    const sttKey =
      sttProvider === 'elevenlabs' ? keys.elevenlabs : keys.deepgram;
    if (sttKey?.state === 'rejected') {
      return `${sttName} rejected your API key. Replace it above to start a live session.`;
    }
    if (sttKey?.state === 'unreadable') {
      return `Your ${sttName} key could not be read from ${keyStorePhrase(keys.store?.kind)}. Check it above.`;
    }
    if (sttKey?.state === 'notSet') {
      return `Add your ${sttName} API key above to start a live session.`;
    }
  }
  return 'Ready.';
}

const defaultNotesRatio = 0.5;

/** Panel sizes as the settings file keeps them: a default is kept as none. */
function panelSizes(sidebarWidth: number | null, notesRatio: number) {
  return {
    sidebarWidth: sidebarWidth === null ? null : Math.round(sidebarWidth),
    notesRatio: notesRatio === defaultNotesRatio ? null : notesRatio,
  };
}

// Native Tab scrolling can leave a focused button behind the sticky search
// controls. Measure after focus scrolling, since the controls wrap on narrow screens.
function revealCitationReturn(button: HTMLButtonElement) {
  requestAnimationFrame(() => {
    if (!button.isConnected || document.activeElement !== button) return;
    const panel = button.closest<HTMLElement>('.transcript-scroll');
    if (!panel) return;
    const find = panel.querySelector('.live-find');
    const top =
      find?.getBoundingClientRect().bottom ?? panel.getBoundingClientRect().top;
    const style = getComputedStyle(button);
    const ring =
      parseFloat(style.outlineWidth) + parseFloat(style.outlineOffset);
    const overlap = top + ring - button.getBoundingClientRect().top;
    if (overlap > 0) panel.scrollTop -= Math.ceil(overlap);

    // Revealing the button inside the panel can move it below the window.
    const visible = button.getBoundingClientRect();
    if (visible.top < 0 || visible.bottom > window.innerHeight)
      button.scrollIntoView({ block: 'nearest', inline: 'nearest' });
  });
}

// Park focus before React removes the line. Its replacement may be in a
// different speaker group, so look it up after the commit finishes.
function keepTranscriptFocus(line: HTMLElement | null) {
  if (!line) return;
  const id = line.id;
  return () => {
    const active = document.activeElement;
    if (!line.contains(active)) return;
    const panel = line.closest<HTMLElement>('[role="tabpanel"]');
    if (!panel) return;
    // Mark and My definitions share styling, but only Mark toggles a bookmark.
    const lookup = '.transcript-mark[aria-haspopup="dialog"]';
    const mark = '.transcript-mark[aria-pressed]';
    const fromLookup = active?.matches(lookup);
    const fromAction = fromLookup || active?.matches(mark);
    const wasEcho = line.matches('.is-echo');
    panel.focus({ preventScroll: true });
    if (!fromAction && !wasEcho) return;
    queueMicrotask(() => {
      if (document.activeElement !== panel) return;
      const replacement = document.getElementById(id);
      let target: HTMLElement | null = null;
      if (replacement && panel.contains(replacement)) {
        // Restoring a likely echo also returns to Mark, even with a glossary match.
        target =
          replacement.querySelector<HTMLButtonElement>(
            `${fromLookup ? lookup : mark}, .transcript-echo-actions button`,
          ) ?? replacement;
      } else if (fromAction) {
        target = panel.querySelector('.transcript-echo-toggle');
      }
      if (!target) return;
      // The reader may have scrolled away while the update was in flight.
      const bounds = panel.getBoundingClientRect();
      const rect = target.getBoundingClientRect();
      const x = rect.left + rect.width / 2;
      const y = rect.top + rect.height / 2;
      if (
        x >= Math.max(bounds.left, 0) &&
        x < Math.min(bounds.right, window.innerWidth) &&
        y >= Math.max(bounds.top, 0) &&
        y < Math.min(bounds.bottom, window.innerHeight) &&
        // Sticky search and jump controls can obscure an otherwise visible row.
        target.contains(document.elementFromPoint(x, y))
      )
        target.focus({ preventScroll: true });
    });
  };
}

/** What native answers a save for text that is no longer open. */
const TEXT_REPLACED = 'Other notes are open now.';
const focusLines = (focus: string) =>
  focus
    .split('\n')
    .map((line) => line.trim())
    .filter(Boolean);

const liveLineElement = (id: string) => `transcript-line-${id}`;

/** The live transcript, line by line, as a selection of it sees them. */
function transcriptRows(state: Snapshot, showEchoes: boolean): TranscriptRow[] {
  return transcriptLines(state).map(({ segment, echo }) => {
    const { speakerId } = segment;
    const merges = state.speakerMerges;
    return {
      id: segment.id,
      atMs: segment.atMs,
      text: segment.text,
      speaker:
        speakerId === undefined
          ? segment.speaker
          : (state.speakerNames?.[mergedSpeaker(speakerId, merges)] ??
            (merges?.[speakerId] === undefined
              ? segment.speaker
              : speakerLabel(speakerId, state.speakerNames, merges))),
      // Rust holds neither kind of echo among a live call's lines.
      leftOut: echo
        ? echo.kept
          ? 'kept'
          : 'echo'
        : segment.partial
          ? 'forming'
          : undefined,
      hidden: !showEchoes && !visibleTranscriptLine({ echo }),
    };
  });
}

function Notebook() {
  const [measureShell, shellWidth] = useElementWidth();
  // Layout preferences, never meeting data: kept in the settings file.
  const [preferredListWidth, setPreferredListWidth] = useState<number | null>(
    null,
  );
  const [notesRatio, setNotesRatio] = useState(defaultNotesRatio);
  // Saving starts once the saved sizes are in, so the defaults shown while
  // they load never overwrite them.
  const [panelsLoaded, setPanelsLoaded] = useState(false);
  // What the file holds, so only a real change is written.
  const savedPanels = useRef('');
  useEffect(() => {
    let alive = true;
    void savedPanelSizes().then((saved) => {
      if (!alive) return;
      if (saved.sidebarWidth !== null)
        setPreferredListWidth(saved.sidebarWidth);
      if (saved.notesRatio !== null) setNotesRatio(saved.notesRatio);
      savedPanels.current = JSON.stringify(
        panelSizes(saved.sidebarWidth, saved.notesRatio ?? defaultNotesRatio),
      );
      setPanelsLoaded(true);
    });
    return () => {
      alive = false;
    };
  }, []);
  useEffect(() => {
    if (!panelsLoaded) return;
    const next = panelSizes(preferredListWidth, notesRatio);
    if (JSON.stringify(next) === savedPanels.current) return;
    savedPanels.current = JSON.stringify(next);
    savePanelSizes(next);
  }, [panelsLoaded, preferredListWidth, notesRatio]);
  // Remounts the settings that read their own value after Reset settings.
  const [settingsEpoch, setSettingsEpoch] = useState(0);
  const screenReading = useScreenReading(settingsEpoch);
  const panelSizesHeading = useRef<HTMLHeadingElement>(null);
  const listResizable = shellWidth >= 1000;
  const listDefault = shellWidth > 1200 ? 248 : shellWidth > 1150 ? 220 : 205;
  const listMax = Math.max(200, Math.min(400, shellWidth - 480));
  const listWidth = boundWidth(preferredListWidth ?? listDefault, 200, listMax);
  const [measureGrid, gridWidth] = useElementWidth(listWidth);
  const splitContent = shellWidth > 760 && gridWidth >= 600;
  const notesMax = Math.max(260, gridWidth - 28 - 290);
  const notesWidth = boundWidth((gridWidth - 28) * notesRatio, 260, notesMax);
  const resizeNotes = (value: number) =>
    setNotesRatio(value / (gridWidth - 28));
  const { state, setState, error, setError, busy, run } =
    useSession<Snapshot>();
  const platform = usePlatform();
  const microphone = useMicrophone();
  const capture = useCaptureControl();
  // A session fed by a selected application alone, with the microphone off
  // (macOS builds); null otherwise.
  const sourceApp = sourceOnlyApplication(capture.state, microphone.state);
  const [startPending, setStartPending] = useState(false);
  const [startInstalled, setStartInstalled] = useState(false);
  // A start that ends dictation first: not sent yet, cancelled before it was
  // sent, or sent while the status still showed the operation in `asked`.
  const [startStep, setStartStep] = useState<
    'unsent' | 'cancelled' | { asked: string | null } | null
  >(null);
  const startCancelled = useRef(false);
  const cancelQueuedStart = useRef(() => {});
  const shownOperation = useRef<string | null>(null);
  shownOperation.current = capture.state?.stopTarget.operation ?? null;
  const speakerSuggestions = useSpeakerNameSuggestions(state);
  const [editingSpeaker, setEditingSpeaker] = useState<{
    key: string;
    speakerId: number;
  } | null>(null);
  useEffect(() => {
    if (startPending && state?.live && state.status === 'running')
      setStartInstalled(true);
  }, [startPending, state?.live, state?.status]);
  useEffect(() => {
    if (!state?.sources?.echoes?.length) setShowEchoes(false);
  }, [state?.sources?.echoes?.length]);
  const startButton = useRef<HTMLButtonElement>(null);
  const resumeButton = useRef<HTMLButtonElement>(null);
  /** The start under way was Resume, where a cancelled one returns to. */
  const resuming = useRef(false);
  /** A start was pressed and has not gone live, so if it is cancelled the
   * keyboard returns to the Start it was pressed on. */
  const starting = useRef(false);
  const cancelButton = useRef<HTMLButtonElement | null>(null);
  const stopButton = useRef<HTMLButtonElement | null>(null);
  const restoreStartFocus = useRef(false);
  const focusCancel = useRef(false);
  const focusStop = useRef(false);
  const rememberCancel = useCallback((node: HTMLButtonElement | null) => {
    // Cancel is disabled at the end of a start, which drops its focus.
    if (
      !node &&
      (cancelButton.current === document.activeElement ||
        (focusCancel.current && document.activeElement === document.body))
    )
      restoreStartFocus.current = true;
    if (!node) focusCancel.current = false;
    cancelButton.current = node;
  }, []);
  const rememberStop = useCallback((node: HTMLButtonElement | null) => {
    if (!node && stopButton.current === document.activeElement)
      restoreStartFocus.current = true;
    // Cancel start had focus when the session went live, or the session went
    // live before Cancel could be shown: Stop takes it over, so the keyboard
    // stays where it was.
    if (
      node &&
      (restoreStartFocus.current || focusCancel.current) &&
      document.activeElement === document.body
    ) {
      restoreStartFocus.current = false;
      focusCancel.current = false;
      node.focus();
      // Still disabled: it takes the focus as soon as it can be pressed.
      focusStop.current = document.activeElement !== node;
    }
    stopButton.current = node;
  }, []);
  const preparing =
    capture.state?.startup === 'loading' ||
    capture.state?.startup === 'cancelling' ||
    (startPending && !startInstalled);
  const cancelling =
    capture.state?.startup === 'cancelling' || startStep === 'cancelled';
  const canCancelStart =
    startStep === 'unsent' ||
    (capture.state?.startup === 'loading' &&
      startStep !== 'cancelled' &&
      startStep?.asked !== (capture.state.stopTarget.operation ?? null));
  const finishing = capture.state?.phase === 'stopping';
  // Pre-filled meeting title from an opt-in calendar pre-call prompt or Calendar Home.
  type PendingTitleOrigin = 'agenda' | 'precall' | 'manual' | null;
  const [meetingTitle, setMeetingTitle] = useState<string | null>(null);
  const meetingTitleRef = useRef<string | null>(null);
  const [pendingTitleOrigin, setPendingTitleOrigin] =
    useState<PendingTitleOrigin>(null);
  const pendingTitleOriginRef = useRef<PendingTitleOrigin>(null);
  const setPendingTitle = useCallback(
    (title: string | null, origin: PendingTitleOrigin) => {
      pendingTitleOriginRef.current = origin;
      setPendingTitleOrigin(origin);
      meetingTitleRef.current = title;
      setMeetingTitle(title);
    },
    [],
  );
  const [preparedCalendarEvent, setPreparedCalendarEvent] =
    useState<PreparedCalendarEvent | null>(null);
  const preparedCalendarEventRef = useRef<PreparedCalendarEvent | null>(null);
  // The meeting asked for last: the one shown, or the one still opening.
  const wantedCalendarEvent = useRef<PreparedCalendarEvent | null>(null);
  // The meeting a Start is for, or null for the person's own notes: what they
  // had chosen when they pressed it, or chose since. A removed event is not a
  // choice, so it changes what is wanted but not this.
  const startFor = useRef<PreparedCalendarEvent | null>(null);
  // From when a Start is sent until its answer, a removed event waits here.
  const startSent = useRef(false);
  const removedMeanwhile = useRef<(() => void) | null>(null);
  // Bumped when a meeting's saved notes or focus may have changed, so the
  // agenda's markers are read again.
  const [preparedMarkersRevision, setPreparedMarkersRevision] = useState(0);
  const setPreparedCalendar = useCallback(
    (next: PreparedCalendarEvent | null) => {
      preparedCalendarEventRef.current = next;
      setPreparedCalendarEvent(next);
    },
    [],
  );
  /** The meeting is no longer prepared and the text on screen stays: its
   * session has started, or native has already cleared it. */
  const leavePreparedCalendar = useCallback(() => {
    wantedCalendarEvent.current = null;
    setPreparedCalendar(null);
    setPreparedMarkersRevision((n) => n + 1);
  }, [setPreparedCalendar]);
  /** Brings the free working copy back, by the person's choice or not. */
  const closePreparedCalendar = useRef<
    (onShown: () => void, chosen?: boolean) => void
  >(() => {});
  const forgetAgendaTitle = useCallback(() => {
    if (pendingTitleOriginRef.current === 'agenda') setPendingTitle(null, null);
  }, [setPendingTitle]);
  const [calendarSnap, setCalendarSnap] =
    useState<CalendarAgendaSnapshot | null>(null);
  const [directCalendarStatus, setDirectCalendarStatus] =
    useState<DirectCalendarStatus>(UNAVAILABLE_DIRECT_CALENDAR_STATUS);
  const [directBackendRegistered, setDirectBackendRegistered] = useState(false);
  const [directBusyAccountIds, setDirectBusyAccountIds] = useState<
    Record<string, boolean>
  >({});
  const setDirectAccountBusy = useCallback(
    (accountId: string, isBusy: boolean) => {
      setDirectBusyAccountIds((prev) => {
        if (isBusy) {
          if (prev[accountId]) return prev;
          return { ...prev, [accountId]: true };
        }
        if (!prev[accountId]) return prev;
        const next = { ...prev };
        delete next[accountId];
        return next;
      });
    },
    [],
  );
  const [directActionError, setDirectActionError] = useState('');
  /** The last sign-in that failed, shown on that provider's card with Retry. */
  const [directConnectFailure, setDirectConnectFailure] = useState<{
    provider: DirectCalendarProvider;
    message: string;
  } | null>(null);
  const [calendarBusy, setCalendarBusy] = useState(false);
  const [calendarError, setCalendarError] = useState('');
  const [scheduleGlanceOpen, setScheduleGlanceOpen] = useState(false);
  const scheduleGlanceTrigger = useRef<HTMLButtonElement>(null);
  const calendarRevision = useRef(0);
  const directCalendarCursor = useRef<DirectCalendarCursor>({
    lifetime: null,
    revision: 0,
  });
  const directMountedRef = useRef(true);
  const directAccountReqSeq = useRef<Record<string, number>>({});
  const nextDirectAccountSeq = (accountId: string) => {
    const next = (directAccountReqSeq.current[accountId] ?? 0) + 1;
    directAccountReqSeq.current[accountId] = next;
    return next;
  };
  const isCurrentDirectAccountSeq = (accountId: string, seq: number) =>
    directMountedRef.current && directAccountReqSeq.current[accountId] === seq;
  useEffect(() => {
    directMountedRef.current = true;
    return () => {
      directMountedRef.current = false;
    };
  }, []);
  const [nowEpochS, setNowEpochS] = useState(() =>
    Math.floor(Date.now() / 1000),
  );
  const applyCalendarSnapshot = useCallback(
    (next: CalendarAgendaSnapshot) => {
      if (next.revision < calendarRevision.current) return;
      calendarRevision.current = next.revision;
      setCalendarSnap(next);
      if (
        !next.agendaEnabled ||
        next.permission === 'denied' ||
        next.permission === 'off'
      ) {
        const currentPrepared = wantedCalendarEvent.current;
        if (
          !currentPrepared ||
          !isDirectOccurrenceKey(currentPrepared.occurrenceKey)
        )
          closePreparedCalendar.current(forgetAgendaTitle);
      }
    },
    [forgetAgendaTitle],
  );
  const applyDirectCalendarStatus = useCallback(
    (next: DirectCalendarStatus): boolean => {
      if (!directMountedRef.current) return false;
      if (
        !shouldAcceptDirectCalendarStatus(directCalendarCursor.current, next)
      ) {
        return false;
      }
      directCalendarCursor.current = {
        lifetime: next.lifetime,
        revision: next.revision,
      };
      setDirectCalendarStatus(next);
      const currentPrepared = wantedCalendarEvent.current;
      if (
        currentPrepared &&
        isDirectOccurrenceKey(currentPrepared.occurrenceKey)
      ) {
        const stillPresent = mergeAgendaEvents([], next).some(
          (event) => event.occurrenceKey === currentPrepared.occurrenceKey,
        );
        if (!stillPresent) closePreparedCalendar.current(forgetAgendaTitle);
      }
      return true;
    },
    [forgetAgendaTitle],
  );
  useEffect(() => {
    let disposed = false;
    let stop: (() => void) | undefined;
    let stopDirect: (() => void) | undefined;
    void calendarAgenda()
      .then((next) => {
        if (!disposed && isCalendarAgendaSnapshot(next)) {
          applyCalendarSnapshot(next);
        }
      })
      .catch(() => {});
    void watchCalendarAgenda((next) => {
      if (!disposed) applyCalendarSnapshot(next);
    })
      .then((unlisten) => {
        if (disposed) unlisten();
        else stop = unlisten;
      })
      .catch(() => {});
    // Subscribe before reading the initial snapshot so an event emitted while
    // startup is in flight is never missed, and stale reads still lose on cursor.
    void watchDirectCalendar((next) => {
      if (!disposed) {
        setDirectBackendRegistered(true);
        applyDirectCalendarStatus(next);
      }
    })
      .then((unlisten) => {
        if (disposed) {
          unlisten();
          return;
        }
        stopDirect = unlisten;
        void readDirectCalendarStatus()
          .then(({ status: next, backendRegistered }) => {
            if (disposed) return;
            if (
              backendRegistered ||
              directCalendarCursor.current.lifetime === null
            ) {
              setDirectBackendRegistered(backendRegistered);
            }
            if (backendRegistered) applyDirectCalendarStatus(next);
          })
          .catch(() => {});
      })
      .catch(() => {});
    return () => {
      disposed = true;
      stop?.();
      stopDirect?.();
    };
  }, [applyCalendarSnapshot, applyDirectCalendarStatus, settingsEpoch]);
  useEffect(() => {
    if (
      !calendarSnap?.agendaEnabled &&
      directCalendarStatus.accounts.length === 0
    ) {
      return;
    }
    setNowEpochS(Math.floor(Date.now() / 1000));
    const timer = window.setInterval(
      () => setNowEpochS(Math.floor(Date.now() / 1000)),
      30_000,
    );
    return () => window.clearInterval(timer);
  }, [calendarSnap?.agendaEnabled, directCalendarStatus.accounts.length]);
  const liveSessionRunning = !!state?.live && state.status !== 'ended';
  const prevLiveRunning = useRef(false);
  useEffect(() => {
    const wasLive = prevLiveRunning.current;
    prevLiveRunning.current = liveSessionRunning;
    if (liveSessionRunning && !wasLive) {
      setScheduleGlanceOpen(false);
      leavePreparedCalendar();
    } else if (!liveSessionRunning && wasLive) {
      setScheduleGlanceOpen(false);
      void calendarAgenda()
        .then((next) => {
          if (isCalendarAgendaSnapshot(next)) applyCalendarSnapshot(next);
        })
        .catch(() => {});
    }
  }, [liveSessionRunning, applyCalendarSnapshot, leavePreparedCalendar]);
  const enableCalendarAgenda = () => {
    setCalendarBusy(true);
    setCalendarError('');
    void setCalendarAgenda(true)
      .then((next) => {
        if (isCalendarAgendaSnapshot(next)) applyCalendarSnapshot(next);
      })
      .catch(() => {
        setCalendarError('Could not turn on the Apple Calendar agenda.');
      })
      .finally(() => setCalendarBusy(false));
  };
  const refreshAgendaNow = () => {
    // Without access, ask macOS again: a request returns the current decision
    // without a prompt, where a refresh can read a status macOS has not
    // updated since TalkQTE started (src-tauri/src/calendar.rs).
    if (
      calendarSnap?.agendaEnabled &&
      (calendarSnap.permission === 'off' ||
        calendarSnap.permission === 'denied')
    ) {
      enableCalendarAgenda();
      return;
    }
    setCalendarBusy(true);
    setCalendarError('');
    void refreshCalendarAgenda()
      .then((next) => {
        if (isCalendarAgendaSnapshot(next)) applyCalendarSnapshot(next);
      })
      .catch(() => {
        setCalendarError('Could not refresh Apple Calendar. Try again.');
      })
      .finally(() => setCalendarBusy(false));
  };
  // Coming back to TalkQTE (for example from System Settings) while Calendar
  // access is missing asks macOS again, so a switch turned on there applies
  // without a restart.
  useRecheckOnReturn(
    !!calendarSnap &&
      calendarSnap.agendaEnabled &&
      (calendarSnap.permission === 'off' ||
        calendarSnap.permission === 'denied') &&
      !calendarBusy,
    enableCalendarAgenda,
    2000,
  );
  const openSystemCalendarSettings = () => {
    setCalendarError('');
    void openCalendarSettings().catch(() => {
      setCalendarError('Could not open System Settings.');
    });
  };
  const toggleScheduleGlance = () => {
    setScheduleGlanceOpen((wasOpen) => {
      const nextOpen = !wasOpen;
      if (nextOpen) {
        setCalendarError('');
        void calendarAgenda()
          .then((next) => {
            if (isCalendarAgendaSnapshot(next)) applyCalendarSnapshot(next);
          })
          .catch(() => {});
      }
      return nextOpen;
    });
  };
  const closeScheduleGlance = useCallback(() => {
    setScheduleGlanceOpen(false);
    requestAnimationFrame(() => scheduleGlanceTrigger.current?.focus());
  }, []);
  // While other text opens, Notes and Focus are read-only, so nothing typed
  // can be saved into it. Several openings run one after another; the fields
  // are free again after the last, whatever became of it.
  const [hold, setHold] = useState('');
  const [holdNoticed, setHoldNoticed] = useState(false);
  const opening = useRef(0);
  /** `state.text` as Notes and Focus show it: which text a save is for. */
  const shownText = useRef<number | undefined>(undefined);
  const lastOpening = useRef<Promise<unknown>>(Promise.resolve());
  const openError = useRef('');
  // A Start that replaces an ended session's text holds the fields too, from
  // when it is sent: what is typed after that would go into the new text.
  const startHolds = useRef(false);
  const statusNow = useRef(state?.status);
  statusNow.current = state?.status;
  const held = () => opening.current > 0 || startHolds.current;
  const freeFields = () => {
    if (!held()) setHold('');
  };
  const titleField = useRef<HTMLInputElement>(null);
  // The fields turn read-only with the next render. An edit made before it is
  // stopped here: undone afterwards, it would leave the cursor at the end.
  // The title refuses edits only while something opens, not during a Start.
  useEffect(() => {
    const stop = (event: InputEvent) => {
      if (
        (held() &&
          (event.target === notesEditor.current ||
            event.target === focusField.current)) ||
        (opening.current > 0 && event.target === titleField.current)
      )
        event.preventDefault();
    };
    document.addEventListener('beforeinput', stop);
    return () => document.removeEventListener('beforeinput', stop);
  }, []);
  const holdFields = (reason: string, open: () => Promise<void>) => {
    // Notes are saved with each key, Focus on leaving it. Only the first hold
    // submits it: by the next, native may hold another meeting's text.
    if (
      opening.current === 0 &&
      document.activeElement === focusField.current &&
      !(dictationRunning.current && lastDictationTarget.current === 'focus')
    )
      submitFocus.current();
    opening.current++;
    setHold(reason);
    const done = lastOpening.current
      .catch(() => {})
      .then(async () => {
        try {
          // The last dictated words are saved where they were spoken.
          if (dictationRunning.current)
            await finishDictation(
              'Dictation is still stopping. Wait a moment and try again.',
            );
          await open();
        } finally {
          opening.current--;
          freeFields();
        }
      });
    lastOpening.current = done;
    return done;
  };
  // Buttons that change this text do nothing meanwhile. They look it, and say
  // so, only once the reason is shown, and never lose the keyboard to it.
  const whenFree = (act: () => void) => () => {
    if (!held()) act();
  };
  const heldButton = holdNoticed
    ? { 'aria-disabled': true, 'data-held': '' }
    : {};
  // Usually over before anyone could notice; said and shown only if not.
  useEffect(() => {
    if (!hold) return;
    const timer = window.setTimeout(() => {
      setHoldNoticed(true);
      setNotice(hold);
    }, 400);
    return () => {
      window.clearTimeout(timer);
      setHoldNoticed(false);
      setNotice((said) => (said === hold ? '' : said));
    };
  }, [hold]);
  // Selecting a meeting makes its saved notes and focus the notebook's (and
  // gives the engine its title for prior context); null brings the free
  // working copy back. Its name and its text show together, or neither does.
  const openCalendarMeeting = (
    next: PreparedCalendarEvent | null,
    onShown: () => void,
    chosen = true,
  ) => {
    if (chosen) startFor.current = next;
    const wanted = wantedCalendarEvent.current;
    if (next?.occurrenceKey === wanted?.occurrenceKey) {
      if (wanted === preparedCalendarEventRef.current) onShown();
      else if (chosen)
        void lastOpening.current.then(
          () => {
            if (!prevLiveRunning.current) onShown();
          },
          () => {},
        );
      return;
    }
    if (!chosen && startSent.current) {
      removedMeanwhile.current = onShown;
      return;
    }
    wantedCalendarEvent.current = next;
    const name = next ? next.title : 'Your own notes';
    void holdFields(
      `Read-only while ${next ? next.title : 'your own notes'} ${next ? 'opens' : 'open'}.`,
      async () => {
        const from =
          preparedCalendarEventRef.current?.title ?? 'your own notes';
        const copy = await openPreparedMeeting(next);
        const refused = refusedFocus();
        // Rendered now: what comes next reads the text from the render.
        flushSync(() => {
          if (copy) applyWorkingCopy(copy);
          setError((shown) => (shown === openError.current ? '' : shown));
          // A session that started meanwhile already has this text.
          if (prevLiveRunning.current) return;
          // A deletion may have cleared this while the meeting opened.
          if (opening.current === 1) wantedCalendarEvent.current = next;
          setPreparedCalendar(next);
          onShown();
          if (copy && refused) keepRefused(refused, from);
        });
      },
    )
      .catch((problem: unknown) => {
        if (wantedCalendarEvent.current === next)
          wantedCalendarEvent.current = preparedCalendarEventRef.current;
        openError.current = `${name} did not open. ${failure(problem, 'Try again.')}`;
        setError(openError.current);
      })
      .finally(() => setPreparedMarkersRevision((n) => n + 1));
  };
  closePreparedCalendar.current = (onShown, chosen = false) =>
    openCalendarMeeting(null, onShown, chosen);
  const prepareCalendarMeeting = (
    event: CalendarAgendaEvent | MergedAgendaEvent,
  ) => {
    // A second click unselects it, unless something else is opening over it.
    if (
      event.occurrenceKey === preparedCalendarEventRef.current?.occurrenceKey &&
      event.occurrenceKey === wantedCalendarEvent.current?.occurrenceKey
    )
      return clearPreparedMeeting();
    const merged = event as Partial<MergedAgendaEvent>;
    const sourceLabel =
      merged.sourceProvider === 'google' ||
      merged.sourceProvider === 'microsoft'
        ? formatDirectProviderName(merged.sourceProvider)
        : 'Apple Calendar';
    openCalendarMeeting(
      {
        occurrenceKey: event.occurrenceKey,
        title: event.title,
        sourceLabel,
        startEpochS: event.startEpochS,
        endEpochS: event.endEpochS,
      },
      () => {
        setPendingTitle(event.title, 'agenda');
        setNotice(
          liveStatus?.available
            ? 'Calendar meeting prepared. Press Start live session when ready.'
            : 'Calendar meeting prepared.',
        );
      },
    );
  };
  // Join: the native side opens the event's own link after checking its
  // host; the window only names the event.
  const joinCalendarMeeting = (event: MergedAgendaEvent) => {
    const ref = directEventRef(event.occurrenceKey);
    if (!ref) return;
    void openMeetingLink(ref).catch((problem: unknown) =>
      setError(
        typeof problem === 'string' && problem
          ? problem
          : 'The meeting link could not be opened.',
      ),
    );
  };
  const clearPreparedMeeting = () =>
    openCalendarMeeting(null, () => setPendingTitle(null, null));
  const directErrorText = (err: unknown, fallback: string) =>
    typeof err === 'string' && err.trim()
      ? err
      : err instanceof Error && err.message.trim()
        ? err.message
        : fallback;
  const handleConnectDirectCalendar = (provider: DirectCalendarProvider) => {
    setDirectActionError('');
    setDirectConnectFailure(null);
    void connectDirectCalendar(provider)
      .then((next) => {
        if (!directMountedRef.current) return;
        setDirectBackendRegistered(true);
        applyDirectCalendarStatus(next);
      })
      .catch((err) => {
        if (!directMountedRef.current) return;
        const message = directErrorText(
          err,
          `Could not connect ${formatDirectProviderName(provider)}.`,
        );
        // A cancelled sign-in is not a failure; anything else stays on the
        // provider's card with Retry until the next attempt.
        if (/cancelled/i.test(message)) setDirectActionError(message);
        else setDirectConnectFailure({ provider, message });
      });
  };
  const handleCancelDirectConnect = () => {
    setDirectActionError('');
    void cancelDirectCalendarConnect()
      .then((next) => {
        if (!directMountedRef.current) return;
        applyDirectCalendarStatus(next);
      })
      .catch((err) => {
        if (!directMountedRef.current) return;
        setDirectActionError(directErrorText(err, 'Could not cancel sign-in.'));
      });
  };
  const handleSelectDirectCalendars = (
    accountId: string,
    calendarIds: string[],
  ) => {
    const seq = nextDirectAccountSeq(accountId);
    setDirectAccountBusy(accountId, true);
    setDirectActionError('');
    void selectDirectCalendars(accountId, calendarIds)
      .then((next) => {
        if (!isCurrentDirectAccountSeq(accountId, seq)) return;
        applyDirectCalendarStatus(next);
      })
      .catch((err) => {
        if (!isCurrentDirectAccountSeq(accountId, seq)) return;
        setDirectActionError(
          directErrorText(err, 'Could not save selected calendars. Try again.'),
        );
      })
      .finally(() => {
        if (isCurrentDirectAccountSeq(accountId, seq)) {
          setDirectAccountBusy(accountId, false);
        }
      });
  };
  /** After a failed sync: whether every failure is only a provider's wait,
   * which the account's own message explains and clears. Any other error, or a
   * status that cannot be read, still needs the alert. */
  const waitExplains = async (
    failures: { accountId: string; error: unknown }[],
  ): Promise<boolean> => {
    const { status, backendRegistered } = await readDirectCalendarStatus();
    if (!backendRegistered || !directMountedRef.current) return false;
    applyDirectCalendarStatus(status);
    return failures.every(({ accountId, error }) => {
      const account = status.accounts.find((a) => a.id === accountId);
      return (
        !!account &&
        directAccountWait(account, Date.now()) !== null &&
        /asked TalkQTE to wait/.test(directErrorText(error, ''))
      );
    });
  };
  const handleSyncDirectAccount = (accountId: string) => {
    const seq = nextDirectAccountSeq(accountId);
    setDirectAccountBusy(accountId, true);
    setDirectActionError('');
    void syncDirectCalendarAccount(accountId)
      .then((next) => {
        if (!isCurrentDirectAccountSeq(accountId, seq)) return;
        applyDirectCalendarStatus(next);
      })
      .catch(async (err) => {
        const waiting = await waitExplains([{ accountId, error: err }]);
        if (waiting || !isCurrentDirectAccountSeq(accountId, seq)) return;
        setDirectActionError(
          directErrorText(err, 'Could not sync calendar account. Try again.'),
        );
      })
      .finally(() => {
        if (isCurrentDirectAccountSeq(accountId, seq)) {
          setDirectAccountBusy(accountId, false);
        }
      });
  };
  // Connected calendars just sync: coming back to TalkQTE refreshes any
  // account not synced in the last five minutes (the host also syncs on
  // launch, on connect, on a selection change and every five minutes).
  useRecheckOnReturn(
    directCalendarStatus.accounts.length > 0,
    () => {
      const staleBefore = Date.now() - 5 * 60 * 1000;
      for (const account of directCalendarStatus.accounts) {
        if (
          account.state === 'syncing' ||
          account.state === 'reconnectRequired' ||
          account.state === 'disconnectFailed' ||
          directAccountWait(account, Date.now()) !== null ||
          directBusyAccountIds[account.id]
        )
          continue;
        if (account.lastSyncedAt == null || account.lastSyncedAt < staleBefore)
          handleSyncDirectAccount(account.id);
      }
    },
    5000,
  );
  const handleSyncAllDirectAccounts = () => {
    const syncable = refreshableDirectAccounts(
      directCalendarStatus,
      Date.now(),
    );
    if (syncable.length === 0) return;
    setCalendarBusy(true);
    setCalendarError('');
    void Promise.allSettled(
      syncable.map((account) => syncDirectCalendarAccount(account.id)),
    )
      .then(async (results) => {
        if (!directMountedRef.current) return;
        const failed: { accountId: string; error: unknown }[] = [];
        results.forEach((result, index) => {
          if (result.status === 'fulfilled') {
            applyDirectCalendarStatus(result.value);
          } else {
            failed.push({
              accountId: syncable[index].id,
              error: result.reason,
            });
          }
        });
        if (failed.length > 0 && !(await waitExplains(failed))) {
          setCalendarError('One or more calendar accounts could not sync.');
        }
      })
      .finally(() => {
        if (directMountedRef.current) setCalendarBusy(false);
      });
  };
  const handleDisconnectDirectAccount = (accountId: string) => {
    const seq = nextDirectAccountSeq(accountId);
    setDirectAccountBusy(accountId, true);
    setDirectActionError('');
    void disconnectDirectCalendarAccount(accountId)
      .then((next) => {
        if (!isCurrentDirectAccountSeq(accountId, seq)) return;
        applyDirectCalendarStatus(next);
      })
      .catch((err) => {
        if (!isCurrentDirectAccountSeq(accountId, seq)) return;
        setDirectActionError(
          directErrorText(
            err,
            'Could not disconnect this account. Retry disconnect.',
          ),
        );
      })
      .finally(() => {
        if (isCurrentDirectAccountSeq(accountId, seq)) {
          setDirectAccountBusy(accountId, false);
        }
      });
  };
  useEffect(() => {
    let disposed = false;
    let stop: (() => void) | undefined;
    void listen<{ title?: string }>('calendar-prompt:start', ({ payload }) => {
      setView('notebook');
      closePreparedCalendar.current(() => {
        if (payload?.title) setPendingTitle(payload.title, 'precall');
      }, true);
    })
      .then((unlisten) => {
        if (disposed) unlisten();
        else stop = unlisten;
      })
      .catch(() => {});
    return () => {
      disposed = true;
      stop?.();
    };
  }, [setPendingTitle]);
  const startLive = () => {
    if (
      state?.status === 'ended' &&
      sessionHistory?.deletedContinuation &&
      !sessionHistory.kept &&
      state.transcript.length > 0
    ) {
      returnHomeTrigger.current = startButton.current;
      setConfirmNewSession(true);
      setConfirmReturnHome(true);
      return;
    }
    launchNewSession();
  };
  // Before a start: a refused one leaves dictation listening. Otherwise it is
  // stopped here, and its last words are saved before Start is sent, since a
  // pending Start holds back every other save.
  const endDictationFor = async (
    start: 'start_live_session' | 'resume_live_session',
    request: { title: string } | undefined,
  ) => {
    await bridge.command(start, { ...request, checkOnly: true });
    if (startCancelled.current || !dictationRunning.current) return;
    await finishDictation(
      'Dictation is still stopping. Wait a moment and try starting again.',
    );
  };
  /** Stops dictation and waits until its last words are saved. */
  const finishDictation = async (tooLong: string) => {
    const alsoWaiting = dictationSaved.current;
    const saved = new Promise<void>((resolve) => {
      dictationSaved.current = () => {
        alsoWaiting?.();
        resolve();
      };
    });
    const late = new Promise<never>((_, reject) =>
      window.setTimeout(() => reject(tooLong), 8_000),
    );
    void dictation.stop();
    try {
      await Promise.race([saved, late]);
    } finally {
      dictationSaved.current = null;
    }
  };
  /** A Start pressed while a meeting opens waits for it, and is dropped if the
   * meeting does not open: the reason is on screen then. */
  const meetingOpened = async () => {
    while (opening.current > 0)
      await Promise.race([
        lastOpening.current,
        new Promise((_, reject) => {
          cancelQueuedStart.current = () => reject(START_CANCELLED);
        }),
      ]).catch(() => {
        throw new Error(START_CANCELLED);
      });
  };
  const sendStart = async (
    start: 'start_live_session' | 'resume_live_session',
    title: () => { title: string } | undefined = () => undefined,
  ) => {
    startCancelled.current = false;
    // While something opens, the choice that opened it stands.
    if (opening.current === 0) startFor.current = wantedCalendarEvent.current;
    let waited = false;
    const wait = () => {
      waited = true;
      setStartStep('unsent');
    };
    try {
      while (!startSent.current) {
        if (opening.current > 0) {
          wait();
          await meetingOpened();
        }
        if (dictationRunning.current) {
          wait();
          try {
            await endDictationFor(start, title());
          } catch (e) {
            if (!startCancelled.current) throw e;
          }
        }
        if (start === 'start_live_session' && statusNow.current === 'ended') {
          if (document.activeElement === focusField.current)
            submitFocus.current();
          startHolds.current = true;
          setHold('Read-only while the session starts.');
        }
        // Read only now: a meeting that just opened brought its own title.
        await bridge
          .command(start, title(), () => {
            if (startCancelled.current) throw new Error(START_CANCELLED);
            if (opening.current > 0) throw new Error(START_WAITS);
            const meeting = startFor.current;
            if (
              !prevLiveRunning.current &&
              meeting?.occurrenceKey !==
                preparedCalendarEventRef.current?.occurrenceKey
            )
              throw new Error(
                `The session did not start because ${meeting?.title ?? 'what you chose'} is no longer selected. It may have been removed from your calendar. Check the notes shown, then press Start again.`,
              );
            startSent.current = true;
            // Rendered before Start is sent: from here Cancel is the native
            // side's, and a click must not name the question that has already
            // ended.
            if (waited)
              flushSync(() => setStartStep({ asked: shownOperation.current }));
          })
          .catch((e: unknown) => {
            if (!(e instanceof Error && e.message === START_WAITS)) throw e;
          })
          .finally(() => {
            startHolds.current = false;
            freeFields();
          });
      }
      removedMeanwhile.current = null;
    } finally {
      startSent.current = false;
      const removed = removedMeanwhile.current;
      removedMeanwhile.current = null;
      // The meeting is still selected after a Start that failed.
      if (removed) closePreparedCalendar.current(removed);
    }
  };
  const launchNewSession = () => {
    // Whichever Start was pressed goes while the session starts.
    focusCancel.current = document.activeElement !== document.body;
    resuming.current = false;
    starting.current = true;
    capture.clearError();
    setStartInstalled(false);
    setStartPending(true);
    setScheduleGlanceOpen(false);
    void run(async () => {
      setNotice('');
      try {
        await sendStart('start_live_session', () =>
          meetingTitleRef.current === null
            ? undefined
            : { title: meetingTitleRef.current },
        );
        leavePreparedCalendar();
        setPendingTitle(null, null);
      } catch (e) {
        // Native cancellation is an expected result, not a startup failure.
        if ((e instanceof Error ? e.message : String(e)) !== START_CANCELLED)
          throw e;
      } finally {
        setStartStep(null);
        setStartPending(false);
      }
    });
  };
  // Resume this meeting: a new session continuing the one that just ended,
  // into the same saved meeting. It starts as Start does: keys are read
  // again and the session's review is approved again.
  const resumeLive = () => {
    focusCancel.current = document.activeElement === resumeButton.current;
    resuming.current = true;
    starting.current = true;
    capture.clearError();
    setStartInstalled(false);
    setStartPending(true);
    setScheduleGlanceOpen(false);
    void run(async () => {
      setNotice('');
      try {
        await sendStart('resume_live_session');
      } catch (e) {
        if ((e instanceof Error ? e.message : String(e)) !== START_CANCELLED)
          throw e;
      } finally {
        setStartStep(null);
        setStartPending(false);
      }
    });
  };
  const [view, setView] = useState<'notebook' | 'meetings' | 'settings'>(
    'notebook',
  );
  const [meetingsTab, setMeetingsTab] = useState<'saved' | 'imported'>('saved');
  const [settingsSection, setSettingsSection] = useState<
    'providers' | 'cues' | 'capture' | 'meetings' | 'integrations' | 'privacy'
  >('providers');
  const openSettingsSection = (
    section:
      | 'providers'
      | 'cues'
      | 'capture'
      | 'meetings'
      | 'integrations'
      | 'privacy' = 'providers',
  ) => {
    setSettingsSection(section);
    setView('settings');
  };
  const openImportedContext = () => {
    setMeetingsTab('imported');
    setView('meetings');
  };
  /** Opens the list of saved meetings from a button on another page. That
   * button goes with its page, so the keyboard is put on the page it opened
   * and not left on nothing. */
  const openSavedMeetings = () => {
    setMeetingsTab('saved');
    setView('meetings');
    requestAnimationFrame(() => {
      if (document.activeElement !== document.body) return;
      (
        document.querySelector<HTMLElement>('.history-page-head h1') ??
        notebookNav.current
      )?.focus();
    });
  };
  // Home's "Calendar settings" lands on the start of the Calendars group
  // (Connected calendars, Apple Calendar prompts and agenda), with its heading
  // at the top and focused, rather than mid-page on the agenda block.
  const openCalendarSettingsSection = () => {
    openSettingsSection('capture');
    requestAnimationFrame(() => {
      const heading = document.getElementById('settings-calendars');
      heading?.scrollIntoView({ block: 'start' });
      heading?.focus({ preventScroll: true });
    });
  };
  const openDirectCalendarsSection = () => {
    openSettingsSection('capture');
    requestAnimationFrame(() => {
      const heading = document.getElementById('direct-calendars-heading');
      heading?.scrollIntoView({ block: 'start' });
      heading?.focus({ preventScroll: true });
    });
  };
  const [updateStatus, setUpdateStatus] = useState<UpdateStatus | null>(null);
  useEffect(() => {
    if (!bridge.desktop) return;
    let alive = true;
    let stop: (() => void) | undefined;
    watchUpdates((next) => {
      if (alive) setUpdateStatus(next);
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
  const updateVersion =
    updateStatus && !updateStatus.hold
      ? (updateStatus.available?.version ?? null)
      : null;
  const openUpdatesSection = () => {
    openSettingsSection('privacy');
    requestAnimationFrame(() => {
      const heading =
        document.getElementById('settings-update-heading') ??
        document.getElementById('settings-group-privacy');
      heading?.scrollIntoView({ block: 'start' });
      heading?.focus({ preventScroll: true });
    });
  };
  // Said in the notebook until the person has been where it is explained.
  const [unreadSettings, setUnreadSettings] =
    useState<SettingsStatus['unread']>();
  useEffect(() => {
    let alive = true;
    void settingsStatus().then(
      (status) => alive && setUnreadSettings(status?.unread),
    );
    return () => {
      alive = false;
    };
  }, []);
  useEffect(() => {
    if (view === 'settings' && settingsSection === 'privacy')
      setUnreadSettings(undefined);
  }, [view, settingsSection]);
  const openSavedSettings = () => {
    openSettingsSection('privacy');
    requestAnimationFrame(() => {
      const heading = document.getElementById('saved-settings');
      heading?.scrollIntoView({ block: 'start' });
      heading?.focus({ preventScroll: true });
    });
  };
  useEffect(() => {
    const applyHash = () => {
      const hash = window.location.hash;
      if (hash === '#settings-providers' || hash === '#live-transcription')
        setSettingsSection('providers');
      else if (hash === '#settings-cues') setSettingsSection('cues');
      else if (
        hash === '#settings-capture' ||
        hash === '#direct-calendars-heading' ||
        hash === '#calendar-agenda-setting' ||
        hash === '#calendar-prompts-setting'
      ) {
        setSettingsSection('capture');
        if (
          hash === '#direct-calendars-heading' ||
          hash === '#calendar-agenda-setting' ||
          hash === '#calendar-prompts-setting'
        ) {
          setView('settings');
        }
      } else if (hash === '#settings-meetings') setSettingsSection('meetings');
      else if (hash === '#settings-integrations')
        setSettingsSection('integrations');
      else if (hash === '#settings-privacy') setSettingsSection('privacy');
    };
    applyHash();
    window.addEventListener('hashchange', applyHash);
    return () => window.removeEventListener('hashchange', applyHash);
  }, []);
  const { refreshDefaultDevice } = microphone;
  useEffect(() => {
    if (!bridge.desktop) return;
    if (view !== 'settings' || settingsSection !== 'capture') return;
    void refreshDefaultDevice();
    const onFocus = () => void refreshDefaultDevice();
    window.addEventListener('focus', onFocus);
    return () => window.removeEventListener('focus', onFocus);
  }, [view, settingsSection, refreshDefaultDevice]);
  const [showEchoes, setShowEchoes] = useState(false);
  const [showInlineCues, setShowInlineCues] = useState(true);
  const [historyRevision, setHistoryRevision] = useState(0);
  const lineTray = useLineTray();
  const [sessionHistory, setSessionHistory] = useState<HistoryStatus | null>(
    null,
  );
  const [confirmNewSession, setConfirmNewSession] = useState(false);
  const [confirmReturnHome, setConfirmReturnHome] = useState(false);
  const [returningHome, setReturningHome] = useState(false);
  const [endedUpdateBusy, setEndedUpdateBusy] = useState(false);
  const [endedUpdateError, setEndedUpdateError] = useState('');
  const returnHomeStayButton = useRef<HTMLButtonElement>(null);
  const returnHomeTrigger = useRef<HTMLElement | null>(null);
  /** The ended session's status was read, or could not be. */
  const [historyRead, setHistoryRead] = useState(false);
  const [keepDeclined, setKeepDeclined] = useState<number | null>(null);
  const openKeptButton = useRef<HTMLButtonElement>(null);
  const keepButton = useRef<HTMLButtonElement>(null);
  /** The keyboard goes to the ended page's main button once that is known. */
  const focusEndedMain = useRef(false);
  useEffect(() => {
    if (confirmReturnHome) returnHomeStayButton.current?.focus();
  }, [confirmReturnHome]);
  const [notesPlanTrigger, setNotesPlanTrigger] = useState(0);
  const [openMeetingRequest, setOpenMeetingRequest] = useState<{
    id: string;
    seq: number;
    /** From a commitment on the checklist: its line, and the way back. Or
     * from a mark after Stop: its line in the transcript. */
    target?: {
      revision: number;
      lineNumber?: number;
      transcriptLineIndex?: number;
    };
    looseEnd?: string;
    /** Opens this series' Since last time instead of the meeting. */
    series?: string;
  } | null>(null);
  const openKeptMeeting = (
    id: string,
    from?: {
      target: {
        revision: number;
        lineNumber?: number;
        transcriptLineIndex?: number;
      };
      looseEnd?: string;
    },
  ) => {
    setMeetingsTab('saved');
    setOpenMeetingRequest((prev) => ({
      id,
      ...from,
      seq: (prev?.seq ?? 0) + 1,
    }));
    setView('meetings');
  };
  /** Opens a series' Since last time in Meetings. */
  const openSeries = (id: string, series: string) => {
    setMeetingsTab('saved');
    setOpenMeetingRequest((prev) => ({
      id,
      series,
      seq: (prev?.seq ?? 0) + 1,
    }));
    setView('meetings');
  };
  // Spent once Saved meetings is left, so coming back shows the list. While
  // the page is up it stays, for Strict Mode to reissue its read.
  const showsSaved = view === 'meetings' && meetingsTab === 'saved';
  useEffect(() => {
    if (!showsSaved) setOpenMeetingRequest(null);
  }, [showsSaved]);
  // The menu bar's Start session…: the notebook with its ordinary start in
  // reach. Nothing is chosen, listed or started.
  const [startRequested, setStartRequested] = useState(0);
  const [stopRequested, setStopRequested] = useState(false);
  useEffect(() => {
    if (!bridge.desktop) return;
    let disposed = false;
    const stops: (() => void)[] = [];
    const sub = <T,>(event: string, handler: (payload: T) => void) => {
      void listen<T>(event, ({ payload }) => handler(payload))
        .then((unlisten) => {
          if (disposed) unlisten();
          else stops.push(unlisten);
        })
        .catch(() => {});
    };
    sub('menu-bar:start-session', () => {
      setView('notebook');
      setStartRequested((count) => count + 1);
    });
    // The menu bar's Stop session… asks here; it never ends in one click.
    sub('menu-bar:stop-session', () => {
      setView('notebook');
      setStopRequested(true);
    });
    sub('meeting-history:changed', () => {
      setHistoryRevision((count) => count + 1);
    });
    sub<string>('meeting:open-panel', (panel) => {
      if (panel !== 'ask' && panel !== 'transcript') return;
      setView('notebook');
      setJump(null);
      setTab(panel);
      setPanelFocus({ panel, seq: Date.now() });
    });
    sub('end-prompt:write-notes', () => {
      setView('notebook');
      setNotesPlanTrigger((count) => count + 1);
    });
    sub<{ id?: string }>('end-prompt:open-meeting', (payload) => {
      if (!payload?.id) return;
      setHistoryRevision((count) => count + 1);
      openKeptMeeting(payload.id);
    });
    return () => {
      disposed = true;
      for (const stop of stops) stop();
    };
  }, []);
  useEffect(() => {
    if (!startRequested) return;
    const button = startButton.current;
    if (!button) return;
    button.scrollIntoView({ block: 'center' });
    button.focus();
  }, [startRequested, view]);
  useEffect(() => {
    if (!preparing || !canCancelStart || !focusCancel.current) return;
    if (document.activeElement === document.body) cancelButton.current?.focus();
  }, [preparing, canCancelStart]);
  const stopDisabled = capture.busy || !capture.state;
  useEffect(() => {
    if (stopDisabled || !focusStop.current) return;
    focusStop.current = false;
    if (document.activeElement === document.body) stopButton.current?.focus();
  }, [stopDisabled]);
  const [panelFocus, setPanelFocus] = useState<{
    panel: 'ask' | 'transcript';
    seq: number;
  } | null>(null);
  const [tab, setTab] = useState<'notes' | 'transcript' | 'ask'>('notes');
  const followUp = useFollowUp(state);
  const sourceId =
    sessionHistory && String(sessionHistory.session) === followUp.draft.session
      ? sessionHistory.kept?.id
      : undefined;
  const removeFollowUp = followUp.remove;
  const [jump, setJump] = useState<{
    pending: boolean;
    line: string;
    session: string;
    from: typeof tab | 'followUp';
    source?: HTMLButtonElement;
  } | null>(null);
  const activeJump =
    tab === 'transcript' &&
    view === 'notebook' &&
    jump?.session === state?.session
      ? jump
      : null;
  const citedLine = activeJump?.line;
  const citation = activeJump?.pending ? activeJump.line : null;
  const backToFollowUp =
    activeJump?.from === 'followUp' && Boolean(activeJump.source?.isConnected);
  const backToNotes = activeJump?.from === 'notes';
  const canReturn = backToFollowUp || backToNotes || activeJump?.from === 'ask';

  function showCitation(
    line: string,
    source?: HTMLButtonElement,
    from: typeof tab | 'followUp' = tab,
  ) {
    if (!state) return;
    setPanelFocus(null);
    setSelecting(null);
    setJump({ line, session: state.session, from, source, pending: true });
    setTab('transcript');
  }

  useLayoutEffect(() => {
    if (jump && !activeJump) setJump(null);
  }, [jump, activeJump]);

  // Cancel pending focus before another panel or session can reuse a line ID.
  useLayoutEffect(() => {
    if (!panelFocus && !citation) return;
    const timer = setTimeout(() => {
      const target = document.getElementById(
        citation
          ? `transcript-line-${citation}`
          : panelFocus?.panel === 'ask'
            ? 'ask-question'
            : 'transcript-tab',
      );
      target?.focus();
      target?.scrollIntoView({ block: 'nearest' });
      if (activeJump) setJump({ ...activeJump, pending: false });
      setPanelFocus(null);
    }, 0);
    return () => clearTimeout(timer);
  }, [panelFocus, citation, activeJump]);
  const transcriptScrollRef = useRef<HTMLDivElement>(null);
  const transcriptPinnedRef = useRef(true);
  const lastTranscriptScrollHeightRef = useRef(0);
  const [transcriptPaused, setTranscriptPaused] = useState(false);
  const [unreadTranscriptCount, setUnreadTranscriptCount] = useState(0);
  const lastSeenTranscriptCountRef = useRef(0);
  const lastTranscriptSessionRef = useRef<string | null>(null);
  const prevTabRef = useRef(tab);
  const liveTranscript = state?.transcript ?? [];
  const lastLiveTranscriptLine = liveTranscript[liveTranscript.length - 1];
  const liveTranscriptSignature = `${liveTranscript.length}:${lastLiveTranscriptLine?.id ?? ''}:${lastLiveTranscriptLine?.text.length ?? 0}:${lastLiveTranscriptLine?.partial ? 1 : 0}`;
  const [findText, setFindText] = useState('');
  const [selectedMatch, setSelectedMatch] = useState<string | null>(null);
  const findInput = useRef<HTMLInputElement>(null);
  const canFind =
    tab === 'transcript' && state?.live && state.status === 'running';
  const glossary = useSessionGlossary(
    state?.live && state.status === 'running' && !finishing
      ? state.session
      : undefined,
  );
  const looseEndsTargetLabel =
    state?.live && (state.status === 'running' || state.status === 'paused')
      ? 'this live session'
      : 'your next live session';
  const [looseEndsFocus, setLooseEndsFocus] = useState<{
    key?: string;
  } | null>(null);
  const settleLooseEndsFocus = useCallback((found: boolean) => {
    setLooseEndsFocus(null);
    if (!found) notebookNav.current?.focus();
  }, []);
  const openLooseEnds = (key?: string) => {
    setLooseEndsFocus({ key });
    setView('notebook');
  };
  const readingPosition = useRef<ReadingPosition | null>(null);
  const marks = useTranscriptMarks(
    state?.live && state.status === 'running' ? state.session : undefined,
    state?.sources?.echoes?.some((echo) => echo.kept)
      ? transcriptLines(state)
          .filter(visibleTranscriptLine)
          .map(({ segment }) => segment)
      : liveTranscript,
    state,
    setError,
  );
  const [markJump, setMarkJump] = useState<{ id: string } | null>(null);
  const markedId =
    canFind && marks.marked.some((line) => line.id === markJump?.id)
      ? markJump?.id
      : null;
  const query = canFind ? findText.trim() : '';
  const matches =
    query && state
      ? transcriptLines(state)
          .filter(
            ({ segment, echo }) =>
              (showEchoes || visibleTranscriptLine({ echo })) &&
              countTextMatches(segment.text, query) > 0,
          )
          .map(({ segment }) => segment.id)
      : [];
  const matchIndex = Math.max(0, matches.indexOf(selectedMatch ?? ''));
  const matchId = markedId ?? matches[matchIndex];
  const reading = !!(query || markedId);
  const matchTarget = () => {
    const line = document.getElementById('transcript-line-' + matchId);
    return markedId ? line : line?.querySelector('mark');
  };
  const moveMatch = (step: number) => {
    if (matches.length) {
      setSelectedMatch(
        matches[(matchIndex + step + matches.length) % matches.length],
      );
    }
  };

  useLayoutEffect(() => {
    if (!markedId || citation) setMarkJump(null);
    if (
      !canFind ||
      citation ||
      state?.session !== lastTranscriptSessionRef.current
    ) {
      setFindText('');
      setSelectedMatch(null);
    }
  }, [canFind, citation, state?.session, markedId]);

  // Speech can arrive out of timestamp order. Preserve the reader's offset
  // even when an earlier turn is inserted, removed or rewrapped.
  const findAnchor = useRef<{
    id: string;
    offset: number;
  } | null>(null);
  const returningToLive = useRef(false);
  useLayoutEffect(() => {
    const panel = transcriptScrollRef.current;
    if (!panel || !matchId) {
      findAnchor.current = null;
      if (panel && returningToLive.current) {
        panel.scrollTop = panel.scrollHeight;
        panel.scrollIntoView({ block: 'nearest' });
      }
      returningToLive.current = false;
      return;
    }
    const target = matchTarget();
    if (!target) return;
    const offset = () =>
      target.getBoundingClientRect().top - panel.getBoundingClientRect().top;
    const previous = findAnchor.current;
    if (previous?.id === matchId) {
      panel.scrollTop += offset() - previous.offset;
    } else {
      if (markedId) target.focus({ preventScroll: true });
      else setSelectedMatch(matchId);
      const bounds = panel.getBoundingClientRect();
      const toolbar = panel.querySelector('.live-find');
      const top = toolbar?.getBoundingClientRect().bottom ?? bounds.top;
      const match = target.getBoundingClientRect();
      const longLine = markedId && match.height > bounds.bottom - top;
      if (match.top < top || match.bottom > bounds.bottom) {
        panel.scrollTop +=
          match.top - (longLine ? top : (top + bounds.bottom) / 2);
      }
      const visible = target.getBoundingClientRect();
      if (longLine) {
        if (visible.top < 0 || visible.top >= window.innerHeight)
          panel.scrollIntoView({ block: 'start' });
      } else if (visible.top < 0 || visible.bottom > window.innerHeight) {
        target.scrollIntoView({ block: 'nearest' });
      }
    }
    findAnchor.current = { id: matchId, offset: offset() };
  });

  useLayoutEffect(() => {
    const panel = transcriptScrollRef.current;
    if (!panel || !matchId) return;
    const observer = new ResizeObserver(() => {
      const target = matchTarget();
      const anchor = findAnchor.current;
      if (target && anchor) {
        panel.scrollTop +=
          target.getBoundingClientRect().top -
          panel.getBoundingClientRect().top -
          anchor.offset;
      }
    });
    observer.observe(panel);
    return () => observer.disconnect();
  }, [matchId, markedId]);

  const renderLineText = (segment: Segment) =>
    query && segment.id === matchId
      ? splitHighlightMatches(segment.text, query).map((part, i) =>
          part.match ? <mark key={i}>{part.text}</mark> : part.text,
        )
      : segment.text;
  const TRANSCRIPT_PIN_THRESHOLD_PX = 48;

  useLayoutEffect(() => {
    const sessionId = state?.session ?? null;
    const sessionChanged = sessionId !== lastTranscriptSessionRef.current;
    if (sessionChanged) {
      lastTranscriptSessionRef.current = sessionId;
      transcriptPinnedRef.current = true;
      lastTranscriptScrollHeightRef.current = 0;
      setTranscriptPaused(false);
      setUnreadTranscriptCount(0);
      lastSeenTranscriptCountRef.current = liveTranscript.length;
    }

    const enteredTranscript =
      tab === 'transcript' && prevTabRef.current !== 'transcript';
    prevTabRef.current = tab;

    if (tab !== 'transcript') {
      lastSeenTranscriptCountRef.current = liveTranscript.length;
      lastTranscriptScrollHeightRef.current = 0;
      return;
    }

    const el = transcriptScrollRef.current;
    if (!el) {
      // Another page is open. Lines that arrive meanwhile are still unread.
      const missed = liveTranscript.length - lastSeenTranscriptCountRef.current;
      if (!transcriptPinnedRef.current && missed > 0)
        setUnreadTranscriptCount((count) => count + missed);
      lastSeenTranscriptCountRef.current = liveTranscript.length;
      return;
    }

    const added = sessionChanged
      ? 0
      : Math.max(0, liveTranscript.length - lastSeenTranscriptCountRef.current);
    lastSeenTranscriptCountRef.current = liveTranscript.length;

    if (citation || reading || glossary.lookingUp) {
      lastTranscriptScrollHeightRef.current = el.scrollHeight;
      return;
    }

    if (enteredTranscript) {
      transcriptPinnedRef.current = true;
      setTranscriptPaused(false);
      setUnreadTranscriptCount(0);
      el.scrollTop = el.scrollHeight;
      lastTranscriptScrollHeightRef.current = el.scrollHeight;
      return;
    }

    const prevScrollHeight = lastTranscriptScrollHeightRef.current;
    const overflows =
      el.scrollHeight - el.clientHeight > TRANSCRIPT_PIN_THRESHOLD_PX;
    const nearBottomNow =
      el.scrollHeight - el.scrollTop - el.clientHeight <=
      TRANSCRIPT_PIN_THRESHOLD_PX;
    const wasNearPrevBottom =
      prevScrollHeight <= el.clientHeight + TRANSCRIPT_PIN_THRESHOLD_PX ||
      prevScrollHeight - el.scrollTop - el.clientHeight <=
        TRANSCRIPT_PIN_THRESHOLD_PX;

    if (
      !overflows ||
      nearBottomNow ||
      (transcriptPinnedRef.current && wasNearPrevBottom)
    ) {
      el.scrollTop = el.scrollHeight;
      transcriptPinnedRef.current = true;
      setTranscriptPaused(false);
      setUnreadTranscriptCount(0);
    } else {
      transcriptPinnedRef.current = false;
      setTranscriptPaused(true);
      if (added > 0) {
        setUnreadTranscriptCount((count) => count + added);
      }
    }
    lastTranscriptScrollHeightRef.current = el.scrollHeight;
  }, [
    tab,
    state?.session,
    liveTranscriptSignature,
    liveTranscript.length,
    citation,
    reading,
  ]);

  // Asking about selected lines takes the transcript's place in its tab.
  const [selecting, setSelecting] = useState<{
    session: string;
    place?: TranscriptPlace;
  } | null>(null);
  const selectingLines =
    selecting &&
    tab === 'transcript' &&
    view === 'notebook' &&
    selecting.session === state?.session
      ? selecting
      : null;
  useLayoutEffect(() => {
    if (selecting && !selectingLines) setSelecting(null);
  }, [selecting, selectingLines]);
  const selectLinesButton = useRef<HTMLButtonElement>(null);
  const leavingLines = useRef<Leaving | null>(null);
  function startSelecting(event: ReactMouseEvent) {
    if (!state) return;
    dropSecondPress(event.nativeEvent);
    const panel = transcriptScrollRef.current;
    const place = readPlace(
      panel?.querySelectorAll('[id^="transcript-line-"]') ?? [],
      panel,
    );
    setJump(null);
    setFindText('');
    setSelectedMatch(null);
    setMarkJump(null);
    // Lines that arrive meanwhile are unread, and don't pull the page down.
    transcriptPinnedRef.current = false;
    setSelecting({ session: state.session, place });
  }
  useLayoutEffect(() => {
    const leaving = leavingLines.current;
    const panel = transcriptScrollRef.current;
    if (selectingLines || !leaving) return;
    leavingLines.current = null;
    if (!panel) return;
    restorePlace(leaving.place, panel);
    const line =
      leaving.line && document.getElementById(liveLineElement(leaving.line));
    // After the commit: `keepTranscriptFocus` takes focus from a line whose
    // ref React's Strict Mode detaches and attaches again.
    queueMicrotask(() => {
      if (line) focusLine(line, panel);
      else selectLinesButton.current?.focus({ preventScroll: true });
    });
    handleTranscriptScroll();
  }, [selectingLines]);
  const selectLines = state?.transcript.some((line) => !line.partial) && (
    <button
      ref={selectLinesButton}
      type="button"
      className="text-button"
      onClick={startSelecting}
    >
      <ListChecks size={14} aria-hidden="true" />
      Select lines
    </button>
  );

  const handleTranscriptScroll = () => {
    if (reading) {
      const anchor = findAnchor.current;
      const panel = transcriptScrollRef.current;
      const target = matchTarget();
      if (anchor && panel && target)
        anchor.offset =
          target.getBoundingClientRect().top -
          panel.getBoundingClientRect().top;
      return;
    }
    const el = transcriptScrollRef.current;
    if (!el) return;
    lastTranscriptScrollHeightRef.current = el.scrollHeight;
    const nearBottom =
      el.scrollHeight - el.scrollTop - el.clientHeight <=
      TRANSCRIPT_PIN_THRESHOLD_PX;
    transcriptPinnedRef.current = nearBottom;
    if (nearBottom) {
      setTranscriptPaused(false);
      setUnreadTranscriptCount(0);
    } else if (
      el.scrollHeight - el.clientHeight >
      TRANSCRIPT_PIN_THRESHOLD_PX
    ) {
      setTranscriptPaused(true);
    }
  };

  const jumpToLatestTranscript = () => {
    returningToLive.current = reading;
    setMarkJump(null);
    setFindText('');
    setSelectedMatch(null);
    const el = transcriptScrollRef.current;
    transcriptPinnedRef.current = true;
    setTranscriptPaused(false);
    setUnreadTranscriptCount(0);
    if (el) {
      el.scrollTop = el.scrollHeight;
      lastTranscriptScrollHeightRef.current = el.scrollHeight;
    }
  };
  const [notes, setNotes] = useState('');
  const [userName, setUserName] = useState('');
  const [nameError, setNameError] = useState('');
  const [focus, setFocus] = useState('');
  const [focusError, setFocusError] = useState('');
  const focusEdit = useRef(0);
  const confirmedFocus = useRef('');
  const pendingFocusSave = useRef<{
    value: string;
    promise: Promise<boolean>;
  } | null>(null);
  // Granola's assistant can propose focus lines; offered only when the
  // connection exists and the server lists that tool.
  const [canSuggest, setCanSuggest] = useState(false);
  const [suggestions, setSuggestions] = useState<string[] | null>(null);
  const [suggesting, setSuggesting] = useState(false);
  const [suggestionError, setSuggestionError] = useState('');
  const suggestionRequest = useRef(0);
  const suggestionButton = useRef<HTMLButtonElement>(null);
  const focusSuggestions = useRef(false);
  const [ticked, setTicked] = useState<string[]>([]);
  const granolaChanged = (status: GranolaStatus) => {
    const available =
      status.connected && status.tools.includes('query_granola_meetings');
    setCanSuggest(available);
    if (!available) {
      // A reply already crossing IPC must not outlive this connection.
      suggestionRequest.current++;
      setSuggesting(false);
      setSuggestions(null);
      setSuggestionError('');
      setTicked([]);
      focusSuggestions.current = false;
    }
  };
  const focusField = useRef<HTMLTextAreaElement>(null);
  // Clear and mouse clicks on Focus dictation skip premature blur validation
  // so an incomplete draft can be cleared or extended by voice; keyboard Tab
  // still submits Focus as usual.
  const clearButton = useRef<HTMLButtonElement>(null);
  const skipFocusBlur = useRef(false);
  const focusDictationTouched = useRef(false);
  const dictationRunning = useRef(false);
  const dictationSaved = useRef<(() => void) | null>(null);
  const submitFocus = useRef(() => {});
  const lastDictationTarget = useRef<DictationTarget | null>(null);
  // All Focus writes share the command queue and latest-request error state.
  const applyFocus = (lines: string[]): Promise<boolean> => {
    const value = lines.join('\n');
    if (pendingFocusSave.current?.value === value)
      return pendingFocusSave.current.promise;
    if (!pendingFocusSave.current && value === confirmedFocus.current) {
      setFocusError('');
      return Promise.resolve(true);
    }
    const text = shownText.current ?? 0;
    const promise = bridge
      .command('set_focus', { lines, text })
      .then(() => {
        // Other text may have opened before this answer.
        if (shownText.current === text) confirmedFocus.current = value;
        if (pendingFocusSave.current?.promise === promise) setFocusError('');
        return true;
      })
      .catch((e: unknown) => {
        if (pendingFocusSave.current?.promise === promise)
          setFocusError(e instanceof Error ? e.message : String(e));
        return false;
      })
      .finally(() => {
        if (pendingFocusSave.current?.promise === promise)
          pendingFocusSave.current = null;
      });
    pendingFocusSave.current = { value, promise };
    return promise;
  };
  const clearFocus = () => {
    focusEdit.current++;
    setFocus('');
    setSuggestions(null);
    setTicked([]);
    void run(() => applyFocus([]));
    setTimeout(() => focusQuietly(focusField.current), 0);
  };
  // The focus as it stood when a live session ended, so the box can say the
  // lines are left over from it until they change.
  const [endedFocus, setEndedFocus] = useState<string | null>(null);
  useEffect(() => {
    if (!state) return;
    setEndedFocus(
      state.live &&
        state.status === 'ended' &&
        (state.transcript.length > 0 || state.notes.trim().length > 0)
        ? state.focus.join('\n')
        : null,
    );
  }, [state?.live, state?.status, state?.transcript.length, state?.notes]);
  // The cap's countdown is said when it first appears, not every minute.
  const lowSaid = useRef(false);
  const lowText = transcriptionLowText(state?.transcription);
  useEffect(() => {
    if (!lowText) {
      lowSaid.current = false;
      return;
    }
    if (lowSaid.current) return;
    lowSaid.current = true;
    setNotice(lowText);
  }, [lowText]);
  // Said once each to assistive technology, through regions that stay
  // mounted: a live region added together with its words is often not read.
  // A new cue is read; its countdown, a hold or an answer are not.
  const [cueNotice, setCueNotice] = useState('');
  const announcedCue = useRef<string | null>(null);
  useEffect(() => {
    const cue = state?.cue;
    if (!cue) {
      setCueNotice('');
      return;
    }
    if (announcedCue.current === cue.id) return;
    announcedCue.current = cue.id;
    setCueNotice(cueAnnouncement(cue));
  }, [state?.cue?.id]);
  const sessionWas = useRef<string | null>(null);
  useEffect(() => {
    const now = state?.live ? (state.status ?? null) : null;
    if (sessionWas.current === 'running' && now !== 'running')
      setNotice('Live session ended.');
    sessionWas.current = now;
  }, [state?.live, state?.status]);
  // The echo count changes with every marked line; only the first is said.
  const echoesSaid = useRef(false);
  useEffect(() => {
    const text = echoText(state?.sources);
    if (!text) {
      echoesSaid.current = false;
      return;
    }
    if (echoesSaid.current) return;
    echoesSaid.current = true;
    setNotice(text);
  }, [state?.sources?.echoDropped]);
  const suggestionList = useRef<HTMLFieldSetElement>(null);
  useEffect(() => {
    if (suggestions === null || !focusSuggestions.current) return;
    focusSuggestions.current = false;
    if (document.hasFocus() && document.activeElement === document.body)
      suggestionList.current?.focus();
  }, [suggestions]);
  const currentFocusLines = () => focusLines(focus);
  // The engine keeps five lines; the ticks are capped to what still fits.
  const roomForSuggestions = Math.max(0, 5 - currentFocusLines().length);
  const suggestFocus = async () => {
    if (suggesting || busy || !canSuggest) return;
    const current = ++suggestionRequest.current;
    setSuggesting(true);
    setSuggestionError('');
    try {
      const lines = await bridge.suggestGranolaFocus();
      if (current !== suggestionRequest.current) return;
      focusSuggestions.current =
        document.hasFocus() &&
        document.activeElement === suggestionButton.current;
      setSuggestions(lines);
      setTicked([]);
    } catch (e) {
      if (current === suggestionRequest.current)
        setSuggestionError(e instanceof Error ? e.message : String(e));
    } finally {
      if (current === suggestionRequest.current) setSuggesting(false);
    }
  };
  const closeSuggestions = () => {
    setSuggestions(null);
    setTicked([]);
    setTimeout(() => focusField.current?.focus(), 0);
  };
  const acceptSuggestions = () =>
    void run(async () => {
      const lines = currentFocusLines();
      for (const line of ticked)
        if (!lines.some((seen) => seen.toLowerCase() === line.toLowerCase()))
          lines.push(line);
      const edit = focusEdit.current;
      if (!(await applyFocus(lines)) || focusEdit.current !== edit) return;
      const restoreFocus = suggestionList.current?.contains(
        document.activeElement,
      );
      setFocus(lines.join('\n'));
      setSuggestions(null);
      setTicked([]);
      if (restoreFocus)
        setTimeout(() => {
          if (document.hasFocus() && document.activeElement === document.body)
            focusField.current?.focus();
        }, 0);
    });
  const initialized = useRef(false);
  // Ordered name saves must not replace edits made while a reply is pending.
  const nameEdit = useRef(0);
  const confirmedName = useRef('');
  const pendingName = useRef<{ value: string; edit: number } | null>(null);
  const [preview, setPreview] = useState<string | null>(null);
  const [exportUpdating, setExportUpdating] = useState(false);
  const [exportCopyStatus, setExportCopyStatus] = useState('');
  const exportCopyReq = useRef(0);
  const exportPre = useRef<HTMLPreElement>(null);
  const [notice, setNotice] = useState('');
  const [liveStatus, setLiveStatus] = useState<LiveStatus | null>(null);
  const [contextItems, setContextItems] = useState<ContextItem[]>([]);
  const [keysAvailable, setKeysAvailable] = useState(false);
  const [initialKeys, setInitialKeys] = useState<KeysStatus | null>(null);
  const [sttProvider, setSttProvider] =
    useState<TranscriptionProvider>('deepgram');
  const [onboardingMode, setOnboardingMode] = useState<
    'idle' | 'auto' | 'manual' | 'skipped' | 'finished'
  >('idle');
  const onboardingChecked = useRef(false);
  const sessionHeading = useRef<HTMLHeadingElement>(null);
  const notebookNav = useRef<HTMLButtonElement>(null);
  const [focusExpanded, setFocusExpanded] = useState(false);
  // A failed background save must stay discoverable even after collapsing Focus.
  useEffect(() => {
    if (focusError || suggestionError) setFocusExpanded(true);
  }, [focusError, suggestionError]);
  useEffect(() => {
    setShowInlineCues(true);
  }, [state?.session]);
  useEffect(() => {
    let disposed = false;
    let stop: (() => void) | undefined;
    bridge
      .watchContext((items) => {
        if (!disposed) setContextItems(Array.isArray(items) ? items : []);
      })
      .then((unsubscribe) => {
        if (disposed) unsubscribe();
        else stop = unsubscribe;
      })
      .catch(() => {});
    return () => {
      disposed = true;
      stop?.();
    };
  }, []);
  useEffect(() => {
    if (!bridge.desktop) return;
    let live = true;
    let stopWatch: (() => void) | undefined;
    keysStatus().then(
      (next) => {
        if (!live) return;
        if (isKeysStatus(next)) {
          setKeysAvailable(true);
          setInitialKeys(next);
        } else {
          setKeysAvailable(false);
        }
      },
      () => {
        if (live) setKeysAvailable(false);
      },
    );
    void watchKeys((next) => {
      if (!live) return;
      setKeysAvailable(true);
      setInitialKeys(next);
    })
      .then((unlisten) => {
        if (!live) unlisten();
        else stopWatch = unlisten;
      })
      .catch(() => {});
    return () => {
      live = false;
      stopWatch?.();
    };
  }, []);
  const showOnboarding =
    view === 'notebook' &&
    (onboardingMode === 'manual' ||
      (onboardingMode === 'auto' && !state?.live && !preparing && !finishing));
  const looseEndsShown = view === 'notebook' && !showOnboarding;
  // The private Loose ends checklist: what the person chose to bring to
  // their next call, held as the last answer Rust gave. The choices are
  // stored as IDs in the meetings index; the rows and their words are read
  // again by Rust every time, and the "covered" ticks stay in memory.
  const nextCall = useNextCall({
    state,
    historyRevision,
    shown: looseEndsShown,
  });
  useEffect(() => {
    if (
      !bridge.desktop ||
      !keysAvailable ||
      !initialKeys ||
      !state ||
      !liveStatus
    )
      return;
    if (onboardingChecked.current) return;
    onboardingChecked.current = true;
    // Auto-open once per launch only when all keys are notSet (an unreadable
    // key is not missing), live transcription is unavailable for that reason
    // (a development or lab launch with its own credentials stays on the
    // notebook) and no session is active.
    if (
      !liveStatus.available &&
      initialKeys.deepgram.state === 'notSet' &&
      (!initialKeys.elevenlabs || initialKeys.elevenlabs.state === 'notSet') &&
      initialKeys.anthropic.state === 'notSet' &&
      (!initialKeys.openai || initialKeys.openai.state === 'notSet') &&
      (!initialKeys.gemini || initialKeys.gemini.state === 'notSet') &&
      !preparing &&
      !finishing &&
      !state.live
    ) {
      setOnboardingMode('auto');
    }
  }, [keysAvailable, initialKeys, preparing, finishing, state, liveStatus]);
  const focusSessionHeading = () => {
    setTimeout(() => sessionHeading.current?.focus(), 0);
  };
  const skipOnboarding = () => {
    setOnboardingMode('skipped');
    setNotice(
      'Setup skipped. Add your keys or run setup again any time in Settings.',
    );
    focusSessionHeading();
  };
  const finishOnboarding = () => {
    setOnboardingMode('finished');
    setNotice(
      liveStatus && !liveStatus.available
        ? 'Setup closed. A session can’t start yet.'
        : 'Setup complete.',
    );
    focusSessionHeading();
  };
  const startFromOnboarding = () => {
    setOnboardingMode('finished');
    if (
      liveStatus?.available &&
      !busy &&
      !startPending &&
      !microphone.active &&
      !dictation.active
    ) {
      void startLive();
    } else {
      focusSessionHeading();
    }
  };
  const reopenOnboarding = () => {
    setOnboardingMode('manual');
    setView('notebook');
  };

  const modal = useRef<HTMLDialogElement>(null);
  const exportButton = useRef<HTMLButtonElement>(null);
  const notesEditor = useRef<HTMLTextAreaElement>(null);
  const transcriptTab = useRef<HTMLButtonElement>(null);
  // The notes last sent to or published by the engine. The engine changes
  // notes on its own only by appending a kept line, so that is the only
  // change the editor takes from a snapshot; a snapshot that lags typing is
  // ignored, and nothing typed meanwhile is lost.
  const engineNotes = useRef('');
  // Where the cursor was in a field whose text is being replaced.
  const cursor = useRef<[HTMLTextAreaElement, number, number] | null>(null);
  useLayoutEffect(() => {
    const [field, start, end] = cursor.current ?? [];
    cursor.current = null;
    if (field && field === document.activeElement)
      field.setSelectionRange(start!, end!);
  });
  /** Shows the notes, focus, and session type the native side now holds,
   * after a meeting is selected or unselected. */
  const applyWorkingCopy = (copy: WorkingCopy) => {
    const field = [notesEditor.current, focusField.current].find(
      (each) => each && each === document.activeElement,
    );
    if (field)
      cursor.current = [field, field.selectionStart, field.selectionEnd];
    engineNotes.current = copy.notes;
    setNotes(copy.notes);
    const lines = copy.focus.join('\n');
    confirmedFocus.current = lines;
    setFocus(lines);
    setState((current) =>
      current && current.sessionMode !== copy.sessionMode
        ? { ...current, sessionMode: copy.sessionMode }
        : current,
    );
  };
  // Text of earlier meetings that a start replaced and that is stored nowhere,
  // oldest first. It stays in its field, read-only, until the person has seen
  // it; `notes` and `focus` are already the current text.
  const [unsavedTexts, setUnsavedTexts] = useState<
    {
      field: 'notes' | 'focus';
      from?: string;
      /** The saved meeting it is from, if returning home closed that one. */
      meeting?: string;
      /** The number of the text a start opened over it. */
      until?: number;
      text: string;
    }[]
  >([]);
  const unsaved = {
    notes: unsavedTexts.find(({ field }) => field === 'notes'),
    focus: unsavedTexts.find(({ field }) => field === 'focus'),
  };
  const focusNow = useRef(focus);
  focusNow.current = focus;
  /** Focus lines native refused, so stored nowhere. Asked before other text
   * is applied. */
  const refusedFocus = () => {
    const lines = focusLines(focusNow.current).join('\n');
    return lines && lines !== confirmedFocus.current ? focusNow.current : '';
  };
  /** Keeps them on screen over the text just opened. */
  const keepRefused = (
    text: string,
    from: string | undefined,
    meeting?: string,
  ) => {
    setUnsavedTexts((shown) => [
      ...shown,
      { field: 'focus', from, meeting, text },
    ]);
    setFocusError('');
    setFocusExpanded(true);
    setNotice(unsavedReason('focus', from, false));
  };
  /** Refused only because other text opened: that is shown by then. */
  const notesNotSaved = (problem: unknown) => {
    if (!String(problem).includes(TEXT_REPLACED)) setError(String(problem));
  };
  // In the same frame as the new text: no key can fall between the two.
  useLayoutEffect(() => {
    if (!state) return;
    const before = shownText.current;
    shownText.current = state.text;
    if (before === undefined || before === state.text) return;
    // Not there if the text was deleted: then it goes.
    const old = state.replaced?.find(({ text }) => text === state.text);
    const title = old?.title;
    const lostNotes =
      old && notes.trim() && ![old.notes, state.notes].includes(notes)
        ? notes
        : undefined;
    const lines = focusLines(focus).join('\n');
    const lostFocus =
      old &&
      lines &&
      ![old.focus, state.focus].some((f) => f?.join('\n') === lines)
        ? focus
        : undefined;
    pendingFocusSave.current = null;
    applyWorkingCopy({
      notes: state.notes,
      focus: state.focus,
      sessionMode: state.sessionMode ?? 'meeting',
    });
    setFocusError('');
    setSuggestions(null);
    setTicked([]);
    if (lostNotes === undefined && lostFocus === undefined) return;
    const until = state.text ?? 0;
    // A session that heard nothing goes back to the notebook's own text.
    const inSession = state.live;
    // Said together: the notice of its end alone would replace the other.
    const ended = !inSession && sessionWas.current === 'running';
    if (ended) sessionWas.current = null;
    setUnsavedTexts((shown) => [
      ...shown,
      ...(lostNotes === undefined
        ? []
        : [{ field: 'notes' as const, from: title, until, text: lostNotes }]),
      ...(lostFocus === undefined
        ? []
        : [{ field: 'focus' as const, from: title, until, text: lostFocus }]),
    ]);
    if (lostFocus !== undefined) setFocusExpanded(true);
    setNotice(
      [
        ended && 'Live session ended.',
        lostNotes !== undefined && unsavedReason('notes', title, inSession),
        lostFocus !== undefined && unsavedReason('focus', title, inSession),
      ]
        .filter(Boolean)
        .join(' '),
    );
  }, [state?.text]);
  // Deleting the meeting it came from takes it off the screen too.
  useEffect(() => {
    setUnsavedTexts((shown) =>
      shown.filter(
        ({ until }) =>
          until === undefined ||
          state?.replaced?.some(({ text }) => text === until),
      ),
    );
  }, [state?.replaced?.length]);
  const showCurrent = (field: 'notes' | 'focus') => {
    flushSync(() => {
      setUnsavedTexts((shown) =>
        shown.filter((text) => text !== unsaved[field]),
      );
      setNotice('');
    });
    const editor = field === 'notes' ? notesEditor.current : focusField.current;
    editor?.focus();
    editor?.setSelectionRange(editor.value.length, editor.value.length);
  };
  const lastClear = useRef<number | undefined>(undefined);
  useEffect(() => {
    if (
      state?.clearedWorkingCopy === undefined ||
      lastClear.current === state.clearedWorkingCopy
    )
      return;
    lastClear.current = state.clearedWorkingCopy;
    applyWorkingCopy({
      notes: state.notes,
      focus: state.focus,
      sessionMode: state.sessionMode ?? 'meeting',
    });
    setPendingTitle(null, null);
    leavePreparedCalendar();
  }, [state?.clearedWorkingCopy]);
  // While a meeting is selected, its markers follow what is typed or chosen.
  useEffect(() => {
    if (!preparedCalendarEvent) return;
    const timer = window.setTimeout(
      () => setPreparedMarkersRevision((n) => n + 1),
      600,
    );
    return () => window.clearTimeout(timer);
  }, [notes, focus, state?.sessionMode, preparedCalendarEvent]);
  const dictatedInto = useRef<number | undefined>(undefined);
  const dictation = useDictation((event) => {
    // Words spoken for text that a start has since replaced.
    // (Unknown after a reload, when they are for the text on screen.)
    if (![undefined, shownText.current].includes(dictatedInto.current)) return;
    if (event.target === 'notes') {
      setNotes((current) => {
        const next = appendDictatedText(current, event.text, 20_000);
        if (next === current) return current;
        engineNotes.current = next;
        void bridge
          .command('update_notes', {
            notes: next,
            text: shownText.current ?? 0,
          })
          .catch(notesNotSaved);
        return next;
      });
    } else {
      focusDictationTouched.current = true;
      focusEdit.current++;
      setFocus((current) => appendDictatedText(current, event.text));
    }
  });
  const rememberDictate = useFocusAfterBusy(dictation.busy);
  if (dictation.state?.target) {
    lastDictationTarget.current = dictation.state.target;
  }
  const dictationTarget =
    dictation.state?.target ?? lastDictationTarget.current;
  // Whether dictation runs, and who waits for its last words. Both follow the
  // render that shows those words, so Notes and Focus are saved by then.
  useEffect(() => {
    if (
      focusDictationTouched.current &&
      !dictation.active &&
      dictation.state &&
      (dictation.state.status === 'off' || dictation.state.status === 'error')
    ) {
      focusDictationTouched.current = false;
      if (
        document.activeElement !== focusField.current ||
        dictationSaved.current
      ) {
        saveFocus();
      }
    }
    dictationRunning.current = dictation.active;
    if (!dictation.active) dictationSaved.current?.();
  }, [dictation.active, dictation.state?.status]);
  const notesFieldVisible =
    view === 'notebook' && !showOnboarding && tab === 'notes';
  const focusFieldVisible =
    view === 'notebook' && !showOnboarding && focusExpanded;
  useEffect(() => {
    if (!dictation.active) return;
    if (
      (dictation.state?.target === 'notes' && !notesFieldVisible) ||
      (dictation.state?.target === 'focus' && !focusFieldVisible)
    ) {
      dictation.stopQuietly();
    }
  }, [
    dictation.active,
    dictation.state?.target,
    notesFieldVisible,
    focusFieldVisible,
  ]);
  const dictationActiveRef = useRef(false);
  dictationActiveRef.current = dictation.active;
  useEffect(
    () => () => {
      if (dictationActiveRef.current) dictation.stopQuietly();
    },
    [],
  );
  useEffect(() => {
    if (!state || !initialized.current) return;
    if (state.notes === engineNotes.current) return;
    if (!state.notes.startsWith(engineNotes.current)) return;
    const added = state.notes.slice(engineNotes.current.length);
    if (!/^\n?\[\d{2}:\d{2}\] [^]*”\n$/.test(added)) return;
    engineNotes.current = state.notes;
    setNotes((current) =>
      current === state.notes
        ? current
        : current.length === 0 || current.endsWith('\n')
          ? current + added.replace(/^\n/, '')
          : `${current}\n${added.replace(/^\n/, '')}`,
    );
  }, [state]);
  useEffect(() => {
    if (state && !initialized.current) {
      initialized.current = true;
      engineNotes.current = state.notes;
      setNotes(state.notes);
      setUserName(state.userName ?? '');
      confirmedName.current = state.userName ?? '';
      setFocus(state.focus.join('\n'));
      confirmedFocus.current = state.focus.join('\n');
    }
  }, [state]);
  const liveStatusSeq = useRef(0);
  const refreshLiveStatus = useCallback(() => {
    const seq = ++liveStatusSeq.current;
    bridge
      .liveStatus()
      .then((status) => {
        if (liveStatusSeq.current === seq) setLiveStatus(status);
      })
      .catch(() => {
        if (liveStatusSeq.current === seq)
          setLiveStatus({
            available: false,
            reason: 'Live transcription status is unavailable.',
          });
      });
    if (bridge.desktop) {
      transcriptionProvider().then(
        (provider) => {
          if (liveStatusSeq.current === seq) setSttProvider(provider);
        },
        () => {},
      );
    }
  }, []);
  useEffect(() => {
    let current = true;
    refreshLiveStatus();
    let stopKeys: (() => void) | undefined;
    if (bridge.desktop) {
      watchKeys(() => {
        if (current) refreshLiveStatus();
      }).then(
        (unlisten) => (current ? (stopKeys = unlisten) : unlisten()),
        () => {},
      );
    }
    return () => {
      current = false;
      liveStatusSeq.current++;
      stopKeys?.();
    };
  }, [refreshLiveStatus, settingsEpoch]);
  const returnToExport = useRef(false);
  useEffect(() => {
    if (preview !== null) modal.current?.showModal();
    else if (modal.current?.open) {
      modal.current.close();
      focusQuietly(exportButton.current);
      // Saving closes the preview while Export is still disabled, so the
      // return waits for it, unless focus has gone somewhere else meanwhile.
      returnToExport.current = document.activeElement !== exportButton.current;
    } else if (returnToExport.current && !busy) {
      returnToExport.current = false;
      const focused = document.activeElement;
      if (focused === document.body || modal.current?.contains(focused))
        exportButton.current?.focus();
    }
  }, [preview, busy]);
  useEffect(() => {
    ++exportCopyReq.current;
    setExportCopyStatus('');
  }, [preview, exportUpdating]);

  const live = !!state?.live && state.status === 'running';
  // The app reports the approval of the session's audio only while it runs;
  // what was transcribed stays so while the session stops and after it.
  const audioApprovedIn = useRef<string | null>(null);
  if (state?.transcription?.audioApproved)
    audioApprovedIn.current = state.session;
  const transcription =
    state?.transcription && audioApprovedIn.current === state.session
      ? { ...state.transcription, audioApproved: true }
      : state?.transcription;
  // Turned off, or stopped by an error or a limit: no cue can come.
  const cuesOff = live && !!capture.state?.processor && !capture.state.approved;
  // A request made with nothing to stop is dropped, not kept for the next
  // session.
  useEffect(() => {
    if (stopRequested && !live && !finishing) setStopRequested(false);
  }, [stopRequested, live, finishing]);
  const stopAsked = useCallback(() => setStopRequested(false), []);
  const turnTimer = useTurnTimer(
    live && !preparing && !finishing && !state.transcription?.stopped
      ? state.session
      : undefined,
    state?.elapsedMs ?? 0,
  );
  const emptyEndedLive =
    !!state?.live &&
    state.status === 'ended' &&
    state.transcript.length === 0 &&
    state.notes.trim().length === 0 &&
    notes.trim().length === 0;
  const sessionLive = !!state?.live && !emptyEndedLive;
  // Browser preview and tests only: a replay of a fictional conversation.
  // The flag comes from the browser tests' stand-in (liveTest.simulate in
  // tests/fixtures/native-microphone.ts); the desktop engine never sends it,
  // so every `simulated` branch is unreachable in the app.
  const simulated = !!state?.simulated && state.status === 'running';
  const isActive = live || simulated || preparing || finishing;
  // Kept meetings cannot be deleted while a session starts, runs, is paused
  // or is still finishing; Rust refuses too (DELETE_WHILE_LIVE).
  const deletionWaits =
    isActive || (!!state?.live && state.status === 'paused');
  const isEnded = sessionLive && !live && !preparing && !finishing;
  // After Stop: the rows nobody ticked, for as long as this page is shown,
  // and the marks the saved meeting holds.
  const wrapUpPage = view === 'notebook' && !showOnboarding && !emptyEndedLive;
  const unticked = useUntickedChecklist({
    state,
    onPage: wrapUpPage,
    questions: nextCall.questions,
    commitments: nextCall.commitments,
    historyRevision,
  });
  const wrapUpMarks = useSavedMarks(
    isEnded && wrapUpPage ? sessionHistory?.kept?.id : undefined,
    historyRevision,
  );
  const lastKnownHistory = useHistoryAvailability(
    [view, live, isEnded, historyRevision, settingsEpoch].join(),
  );
  // Whether this meeting can be saved, for every line that says so.
  const history = sessionHistory?.availability ?? lastKnownHistory;
  // Use only the current snapshot: Rust retains the reason through Stop and
  // clears recording state when the next session replaces this one.
  const recordingWarning = state?.recording?.stopped ? (
    <p className="live-header-notice-line" role="status">
      Audio recording stopped: {state.recording.stopped}{' '}
      {finishing
        ? 'The session is ending.'
        : state.status === 'ended'
          ? 'The session has ended.'
          : live && !state.transcription?.stopped
            ? 'The transcript continues.'
            : ''}
    </p>
  ) : null;
  // "into the session", so 12:40 is not taken for a time of day.
  const recoveryCopyWarning = state?.recoveryCopy ? (
    <p className="live-header-notice-line" role="status">
      {state.recoveryCopy.lastAtMs === undefined
        ? 'No recovery copy of this session yet. If TalkQTE closes now, its transcript and notes can be lost.'
        : `Recovery copy not updated since ${clockTime(state.recoveryCopy.lastAtMs)} into the session. If TalkQTE closes now, later transcript and notes can be lost.`}{' '}
      Check {thisDevice(platform)}’s free disk space.
    </p>
  ) : null;
  useEffect(() => {
    if (!isEnded) {
      setConfirmNewSession(false);
      setConfirmReturnHome(false);
      setEndedUpdateError('');
    }
  }, [isEnded]);
  // After Stop one button is the main one: it opens the saved meeting, or
  // saves one that is not saved yet. Where neither can be done, an export is
  // the only way left to keep it.
  const endedMain =
    !isEnded || !historyRead
      ? null
      : sessionHistory?.kept
        ? 'open'
        : offersToKeep(sessionHistory, keepDeclined) &&
            !(sessionHistory.deletedContinuation && !state?.transcript.length)
          ? 'keep'
          : 'export';
  // It can change long after the press that caused it, under a still pointer.
  useLayoutEffect(settleAfterSession, [endedMain]);
  /** The running session, until the page has shown how it ended. */
  const ran = useRef<{ resumed: boolean } | null>(null);
  const [endedEmpty, setEndedEmpty] = useState<string | null>(null);
  const readyAgain = !!state && !state.live && state.status === 'ready';
  useEffect(() => {
    if (live) {
      starting.current = false;
      ran.current ??= { resumed: resuming.current };
      setEndedEmpty(null);
    } else if (readyAgain && ran.current) {
      // Rust ends a session without lines or notes as if it had not been.
      setEndedEmpty(
        ran.current.resumed
          ? 'The resumed part had no transcript lines or notes, so no transcript was added.'
          : 'That session had no transcript lines or notes, so no meeting was saved.',
      );
      ran.current = null;
    } else if (isEnded) ran.current = null;
  }, [live, readyAgain, isEnded]);
  // Said until the person goes on to something else.
  const endedEmptySeen = useRef(false);
  useEffect(() => {
    if (view === 'notebook') endedEmptySeen.current = !!endedEmpty;
    else if (endedEmptySeen.current) setEndedEmpty(null);
  }, [view, endedEmpty]);
  const liveCaptureBar = live || preparing || finishing;
  const micCheckActive =
    (microphone.active && !microphoneNotCapturing(microphone.state)) ||
    microphone.stopPending ||
    (!!microphone.error && !microphone.state);
  const micCheckBar = !liveCaptureBar && view !== 'settings' && micCheckActive;
  useEffect(() => {
    if (!restoreStartFocus.current || capture.busy) return;
    if (preparing) {
      if (canCancelStart && document.activeElement === document.body)
        cancelButton.current?.focus();
      return;
    }
    if (busy || live || finishing || micCheckBar) {
      // Stop was refused: the keyboard goes back to it.
      if (live && capture.error && document.activeElement === document.body)
        stopButton.current?.focus();
      return;
    }
    restoreStartFocus.current = false;
    if (document.activeElement !== document.body) return;
    // A second Enter on End and save must not start the next session.
    if (view === 'notebook' && !showOnboarding) {
      if (isEnded && !starting.current) {
        focusEndedMain.current = true;
        return;
      }
      focusQuietly(
        (resuming.current && resumeButton.current) ||
          startButton.current ||
          sessionHeading.current,
      );
    } else if (view !== 'settings') notebookNav.current?.focus();
  }, [
    preparing,
    canCancelStart,
    capture.busy,
    busy,
    live,
    finishing,
    micCheckBar,
    view,
    showOnboarding,
  ]);
  // After the effect above, which can ask for it.
  const focusedMain = useRef<HTMLButtonElement | null>(null);
  useEffect(() => {
    // The save can be known only after the offer to save took the focus.
    if (focusedMain.current && !focusedMain.current.isConnected) {
      focusedMain.current = null;
      focusEndedMain.current ||= isEnded;
    }
    if (!focusEndedMain.current) return;
    if (!isEnded || view !== 'notebook' || showOnboarding) {
      focusEndedMain.current = false;
      return;
    }
    const button =
      endedMain === 'open'
        ? openKeptButton.current
        : endedMain === 'keep'
          ? keepButton.current
          : endedMain && exportButton.current;
    if (!button || button.disabled) return;
    focusEndedMain.current = false;
    if (document.activeElement !== document.body) return;
    focusedMain.current = button;
    // A second Enter on End and save does nothing there.
    focusQuietly(button);
  });

  if (!state)
    return (
      <main className="loading">
        <img src="/mark.svg" width="44" height="44" alt="" />
        <h1>TalkQTE</h1>
        <p role={error ? 'alert' : 'status'}>
          {error || 'Opening your notebook…'}
        </p>
        {error && <button onClick={() => location.reload()}>Try again</button>}
      </main>
    );
  const dictationUnavailableReason = (
    target: DictationTarget,
  ): { reason: string; visibleHint: boolean } | null => {
    if (!bridge.desktop) {
      return {
        reason: 'Dictation is available in the desktop app.',
        visibleHint: false,
      };
    }
    if (live || preparing || finishing || simulated) {
      return {
        reason: 'Stop the live session before dictating.',
        visibleHint: false,
      };
    }
    if (microphone.active) {
      return {
        reason: 'Stop the microphone check before dictating.',
        visibleHint: false,
      };
    }
    const sttLabel = sttProvider === 'elevenlabs' ? 'ElevenLabs' : 'Deepgram';
    const sttKeyState =
      sttProvider === 'elevenlabs'
        ? initialKeys?.elevenlabs?.state
        : initialKeys?.deepgram.state;
    if (sttKeyState === 'rejected') {
      return {
        reason: `${sttLabel} rejected your API key. Replace it in Settings to dictate.`,
        visibleHint: true,
      };
    }
    if (sttKeyState === 'unreadable') {
      return {
        reason: `Your ${sttLabel} key could not be read. Check it in Settings.`,
        visibleHint: true,
      };
    }
    if (
      (sttKeyState === 'notSet' || (!initialKeys && keysAvailable)) &&
      !liveStatus?.transcription
    ) {
      return {
        reason: `Add your ${sttLabel} API key in Settings to dictate.`,
        visibleHint: true,
      };
    }
    if (
      dictation.state &&
      (dictation.state.status === 'stopping' ||
        (dictation.state.status === 'error' && !dictation.state.canStart))
    ) {
      return { reason: 'Finishing dictation…', visibleHint: false };
    }
    if (unsaved[target] !== undefined) {
      return {
        reason: `Show the current ${target} before dictating.`,
        visibleHint: false,
      };
    }
    if (dictation.active && dictation.state?.target !== target) {
      return {
        reason: 'Stop dictating before switching fields.',
        visibleHint: false,
      };
    }
    if (dictation.busy) {
      return { reason: 'Updating dictation…', visibleHint: false };
    }
    return null;
  };

  const toggleDictation = (target: DictationTarget) => {
    rememberDictate();
    const activeHere =
      dictation.state?.target === target &&
      (dictation.state.status === 'starting' ||
        dictation.state.status === 'listening');
    if (activeHere) {
      void dictation.stop();
    } else {
      lastDictationTarget.current = target;
      dictatedInto.current = shownText.current;
      void dictation.start(target);
    }
  };

  const notesDictating =
    dictation.state?.target === 'notes' &&
    (dictation.state.status === 'starting' ||
      dictation.state.status === 'listening');
  const notesDictationBlock = notesDictating
    ? null
    : dictationUnavailableReason('notes');
  const notesDictationFeedback = (() => {
    if (
      notesDictating ||
      (dictation.state?.target === 'notes' &&
        dictation.state.status === 'stopping')
    ) {
      return {
        kind: 'status' as const,
        text: dictationStatusLabel(dictation.state),
      };
    }
    if (dictationTarget === 'notes') {
      if (dictation.error) {
        return { kind: 'error' as const, text: dictation.error };
      }
      if (dictation.state?.status === 'error' && dictation.state.message) {
        return { kind: 'error' as const, text: dictation.state.message };
      }
      if (dictation.state?.status === 'off' && dictation.state.message) {
        return { kind: 'status' as const, text: dictation.state.message };
      }
    }
    return null;
  })();

  const focusDictating =
    dictation.state?.target === 'focus' &&
    (dictation.state.status === 'starting' ||
      dictation.state.status === 'listening');
  const focusDictationBlock = focusDictating
    ? null
    : dictationUnavailableReason('focus');
  const focusDictationFeedback = (() => {
    if (
      focusDictating ||
      (dictation.state?.target === 'focus' &&
        dictation.state.status === 'stopping')
    ) {
      return {
        kind: 'status' as const,
        text: dictationStatusLabel(dictation.state),
      };
    }
    if (dictationTarget === 'focus') {
      if (dictation.error) {
        return { kind: 'error' as const, text: dictation.error };
      }
      if (dictation.state?.status === 'error' && dictation.state.message) {
        return { kind: 'error' as const, text: dictation.state.message };
      }
      if (dictation.state?.status === 'off' && dictation.state.message) {
        return { kind: 'status' as const, text: dictation.state.message };
      }
    }
    return null;
  })();
  const holdCue = () => {
    if (!state.cue) return;
    void run(() => bridge.command('inspect_cue', { id: state.cue!.id }));
  };
  const toggleLiveCues = () =>
    void run(() =>
      bridge.command('set_live_cues_paused', { paused: !state.cuesPaused }),
    );
  const dismiss = () => {
    if (!state.cue) return;
    const actionFocus = document.activeElement;
    void run(async () => {
      await bridge.command('respond_to_cue', {
        id: state.cue!.id,
        response: 'dismiss',
      });
      setNotice('Question dismissed.');
      // Only this notebook's explicit dismissal restores focus. Passive expiry
      // and companion events must not move it, nor a reply after the user has
      // already moved to another control or application.
      if (
        document.hasFocus() &&
        (document.activeElement === actionFocus ||
          document.activeElement === document.body)
      ) {
        focusQuietly(
          tab === 'ask'
            ? document.getElementById('ask-question')
            : (notesEditor.current ?? transcriptTab.current),
        );
      }
    });
  };
  // Saving the name leaves other controls enabled and focus where it is. Only
  // an untouched rejected submission reverts to the last confirmed name.
  const saveName = () => {
    const next = userName.trim();
    if (!pendingName.current && next === confirmedName.current) {
      setUserName(next);
      setNameError('');
      return;
    }
    // Deduplicate Enter followed by blur, but queue a different submission.
    if (pendingName.current?.value === next) {
      pendingName.current.edit = nameEdit.current;
      return;
    }
    const request = { value: next, edit: nameEdit.current };
    pendingName.current = request;
    bridge
      .command('set_user_name', { name: next || null })
      .then(() => {
        confirmedName.current = next;
        if (pendingName.current === request) setNameError('');
        if (
          pendingName.current === request &&
          nameEdit.current === request.edit
        )
          setUserName(next);
      })
      .catch((e: unknown) => {
        if (pendingName.current !== request) return;
        setNameError(e instanceof Error ? e.message : String(e));
        if (nameEdit.current === request.edit)
          setUserName(confirmedName.current);
      })
      .finally(() => {
        if (pendingName.current === request) pendingName.current = null;
      });
  };
  const saveFocus = () => {
    // Submitting again also retires a delayed suggestion acceptance.
    focusEdit.current++;
    const lines = currentFocusLines();
    if (
      !pendingFocusSave.current &&
      lines.join('\n') === confirmedFocus.current
    )
      setFocus(confirmedFocus.current);
    // Keep rejected lines and newer drafts editable; replies never replace them.
    void applyFocus(lines);
  };
  submitFocus.current = saveFocus;
  const prepareExport = () =>
    void run(async () => {
      engineNotes.current = notes;
      await bridge.command('update_notes', {
        notes,
        text: shownText.current ?? 0,
      });
      setPreview(await bridge.exportPreview());
    });
  const copyExport = async () => {
    if (!preview?.trim()) return;
    const req = ++exportCopyReq.current;
    setExportCopyStatus('');
    const status = await copyMarkdownToClipboard(preview, exportPre.current);
    if (req === exportCopyReq.current) setExportCopyStatus(status);
  };

  // Said beside the capture source, unless the heading row already says that
  // this session's audio is being recorded, and where.
  const audioKept = state?.recording?.on ? '' : ' · audio not recorded';
  // Resume continues the ended meeting, whether kept or still in memory.
  const canResume =
    isEnded &&
    !sessionHistory?.deletedContinuation &&
    !!liveStatus?.available &&
    ((state?.transcript.length ?? 0) > 0 || !!state?.notes.trim());
  // The visible summary already says where Resume continues; this adds only
  // what it does on top of that.
  const resumeMeetingHelp =
    'Resume adds a marker for the time not transcribed and starts as a new session does: keys are read again, audio goes to transcription again, and earlier lines are never sent to a cue provider.';
  const isReady = !isActive && !isEnded;
  // The only words under Start, and only while it cannot be pressed for this.
  const startWaits = micCheckActive && !!liveStatus?.available;
  const liveUnsavedText = cannotSaveWhileLive(history);
  const endedUnsavedText =
    isEnded && !sessionHistory?.copyWaits
      ? cannotSaveAfterStop(history, (state?.transcript.length ?? 0) > 0)
      : null;
  // Before Start, the heading carries no provider or source copy (owner, 7
  // Dec: providers differ): only a muted future-tense notice while local audio
  // recording is enabled, and Details, which holds the full wording built from
  // the actual providers and sources.
  const readyDisclosure =
    !preparing &&
    !finishing &&
    !live &&
    !simulated &&
    !isEnded &&
    !!liveStatus?.available;
  const recordingNotice =
    readyDisclosure && platform?.os === 'macos' && !!state?.recordAudio;
  // Rust records audio only where the meeting can be saved with it.
  const audioRefused = history !== null && history !== 'on';
  // What hearing means on this platform, before a session.
  const platformHint =
    platform?.os === 'windows' ? (
      <p className="session-hint">
        On Windows, live sessions hear your microphone and, as a second stream,
        system audio: every app except TalkQTE, including the one your call is
        in. Windows does not ask before an app hears this, so starting a session
        is the only consent step. Windows 10 version 2004 or later; on an older
        Windows, sessions hear your microphone only.
      </p>
    ) : notMacos(platform) ? (
      <p className="session-hint">
        On {platformName(platform)}, live sessions hear your microphone only:
        with headphones, that is your side of a call. Hearing another
        application is not available on {platformName(platform)} yet.
      </p>
    ) : null;
  // What Start and Stop do with processing, in the details before Start and
  // in the session details after one.
  const processingDetails = liveStatus?.available ? (
    <>
      <p className="session-start-disclosure">
        Start begins capture
        {(liveStatus.transcription || liveStatus.cueProvider) &&
          ' and processing'}{' '}
        immediately. Stop the live session in the notebook or the menu bar to
        end them.
        {liveStatus.cueProvider &&
          (liveStatus.transcription
            ? ' Pause cues stops cue requests; transcription continues.'
            : ' Pause cues stops cue requests.')}
      </p>
      {liveStatus.liveList && (
        <p className="session-start-disclosure">
          Live list on: about once a minute, recent lines and the list so far go
          to {liveStatus.cueProvider} to keep the topics talked about. Pause
          cues stops it too; turn it off beside the cue controls.
        </p>
      )}
      {screenReading.setup?.supported && screenReading.setup.on === true && (
        <p className="session-start-disclosure">
          {screenReading.setup.access === 'granted'
            ? `TalkQTE also reads the text in the Google Meet or Zoom window on this Mac; no picture is kept or sent, and the text goes to ${liveStatus.cueProvider ?? 'your cue provider'} only with a question you send.`
            : 'The meeting window won’t be read: macOS doesn’t allow it yet. See Settings → Capture & prompts.'}
        </p>
      )}
      {/* The session reads the setting for itself, so it may read the window
        though this page does not know. */}
      {screenReading.unread && platform && !notMacos(platform) && (
        <p className="session-start-disclosure">
          TalkQTE may also read the text in the Google Meet or Zoom window on
          this Mac: it could not read whether that is on. No picture is kept or
          sent, and the text goes to{' '}
          {liveStatus.cueProvider ?? 'your cue provider'} only with a question
          you send.
        </p>
      )}
      {/* Only when notes are selected as prior context; otherwise there is
        nothing more that could be sent. */}
      {contextItems.length > 0 && (
        <p className="session-start-disclosure">
          Separately approved prior context can also be sent under its
          processing review.
        </p>
      )}
      {/* After a session the recording line reports that session's
        recording, so this says what new sessions will do. */}
      {isEnded &&
        state?.recordAudio &&
        platform?.os === 'macos' &&
        !audioRefused && (
          <p className="session-start-disclosure">
            Audio recording is enabled for new sessions on this Mac. Let the
            others know.
          </p>
        )}
    </>
  ) : null;
  // `discard` only from the confirmation: Rust then deletes the meeting, and
  // otherwise only leaves it.
  const executeReturnToNotebookHome = async (
    how: 'leave' | 'save' | 'discard',
  ) => {
    if (returningHome) return;
    setReturningHome(true);
    setEndedUpdateError('');
    setError('');
    startFor.current = null;
    let notice = '';
    let refused = '';
    const from = state?.meetingTitle;
    const meeting = sessionHistory?.kept?.id;
    try {
      await holdFields('Read-only while Notebook home opens.', async () => {
        if (how === 'save') await updateKeptSessionMeeting();
        const copy = await bridge.returnToNotebookHome(how === 'discard');
        if (!copy) return;
        notice = copy.notice ?? '';
        refused = refusedFocus();
        flushSync(() => {
          applyWorkingCopy(copy);
          if (refused) keepRefused(refused, from, meeting);
        });
      });
      setConfirmReturnHome(false);
      setShowEchoes(false);
      setJump(null);
      setTab('notes');
      setHistoryRevision((r) => r + 1);
      if (confirmNewSession) {
        setConfirmNewSession(false);
        launchNewSession();
        if (notice) setError(notice);
        return;
      }
      if (notice) setError(notice);
      setNotice(
        refused
          ? `Returned to Notebook home. ${unsavedReason('focus', from, false)}`
          : 'Returned to Notebook home.',
      );
      focusSessionHeading();
    } catch (problem) {
      setError(
        failure(problem, 'Could not return to Notebook home. Try again.'),
      );
    } finally {
      setReturningHome(false);
    }
  };
  const handleUpdateKeptSession = async () => {
    if (endedUpdateBusy || returningHome) return;
    setEndedUpdateBusy(true);
    setEndedUpdateError('');
    try {
      // Rust says that saved history changed; see `meeting-history:changed`.
      await updateKeptSessionMeeting();
      setConfirmReturnHome(false);
      setNotice('Saved meeting updated.');
    } catch (problem) {
      setEndedUpdateError(
        failure(problem, 'The saved meeting could not be updated.'),
      );
    } finally {
      setEndedUpdateBusy(false);
    }
  };
  const leaving = leaveQuestion(
    confirmNewSession ? 'newSession' : 'home',
    sessionHistory,
    state?.meetingNotes,
  );
  const cancelReturnHome = () => {
    setConfirmNewSession(false);
    setConfirmReturnHome(false);
    const trigger = returnHomeTrigger.current;
    (trigger?.isConnected ? trigger : notebookNav.current)?.focus();
  };
  const handleNotebookNav = (trigger: HTMLElement) => {
    if (view !== 'notebook') {
      setView('notebook');
      return;
    }
    if (!isEnded) return;
    const hasDraftOrWriting =
      state?.meetingNotes === 'draft' || state?.meetingNotes === 'writing';
    const savedCleanly =
      !!sessionHistory?.kept &&
      !sessionHistory.kept.changed &&
      !hasDraftOrWriting;
    if (savedCleanly) {
      void executeReturnToNotebookHome('leave');
    } else {
      setConfirmNewSession(false);
      returnHomeTrigger.current = trigger;
      setConfirmReturnHome(true);
    }
  };
  const hasExportableContent =
    notes.trim().length > 0 ||
    state.transcript.length > 0 ||
    state.meetingNotes === 'kept';
  const showExport = !live && !preparing && !finishing && hasExportableContent;
  const canExport = !busy && showExport;
  const exportLabel = 'Export Markdown…';
  const notebookStateClass = isActive
    ? 'is-live'
    : isEnded
      ? 'is-ended'
      : 'is-ready notebook-idle';

  return (
    <div className="app-shell" ref={measureShell}>
      <aside
        className="meeting-list"
        id="meeting-list"
        aria-label="Notebook navigation"
        style={listResizable ? { width: listWidth } : undefined}
      >
        <div className="meeting-list-inner">
          <a
            className="brand"
            href="#notebook"
            onClick={(e) => {
              e.preventDefault();
              handleNotebookNav(e.currentTarget);
            }}
          >
            <img src="/mark.svg" alt="" />
            TalkQTE
          </a>
          <nav aria-label="Main navigation">
            <button
              ref={notebookNav}
              className={view === 'notebook' ? 'nav-item selected' : 'nav-item'}
              aria-current={view === 'notebook' ? 'page' : undefined}
              onClick={(event) => handleNotebookNav(event.currentTarget)}
            >
              <BookOpen size={19} />
              Notebook
            </button>
            <button
              className={view === 'meetings' ? 'nav-item selected' : 'nav-item'}
              aria-current={view === 'meetings' ? 'page' : undefined}
              onClick={() => setView('meetings')}
            >
              <History size={19} />
              Meetings
            </button>
          </nav>
          <div className="sidebar-bottom">
            <button
              className={view === 'settings' ? 'nav-item selected' : 'nav-item'}
              aria-current={view === 'settings' ? 'page' : undefined}
              onClick={() => setView('settings')}
            >
              <Settings size={19} />
              Settings
              {/* Narrow windows have no room for the notice below. */}
              {updateVersion && (
                <span
                  className="nav-item-update"
                  role="img"
                  aria-label="Update available"
                />
              )}
            </button>
            <BuildVersion
              updateVersion={updateVersion}
              onOpenUpdates={openUpdatesSection}
            />
          </div>
        </div>
        {view === 'notebook' && listResizable && (
          <PanelDivider
            label="Sidebar"
            controls="meeting-list"
            className="list-divider"
            value={listWidth}
            min={200}
            max={listMax}
            onChange={setPreferredListWidth}
          />
        )}
      </aside>

      <main
        className={`workspace ${view !== 'notebook' ? 'wide-workspace' : ''}`}
      >
        <header className="toolbar">
          <div className="breadcrumb">
            {view === 'meetings' ? (
              <History size={16} />
            ) : view === 'settings' ? (
              <Settings size={16} />
            ) : (
              <BookOpen size={16} />
            )}
            {view === 'notebook' && isEnded ? (
              <button
                type="button"
                className="breadcrumb-link"
                onClick={(event) => handleNotebookNav(event.currentTarget)}
              >
                Notebook
              </button>
            ) : (
              <span>
                {view === 'notebook'
                  ? 'Notebook'
                  : view === 'meetings'
                    ? 'Meetings'
                    : 'Settings'}
              </span>
            )}
            {view === 'notebook' && sessionLive && (
              <>
                <ChevronRight size={14} />
                <span>{isEnded ? 'Ended session' : 'Live session'}</span>
              </>
            )}
          </div>
          {!bridge.desktop && (
            <span className="prototype-label">Browser preview</span>
          )}
        </header>
        {(() => {
          // The backend ends the session after transcription stops; until
          // it finishes, the header must not still read as running.
          const transcriptionEnded = live && !!state.transcription?.stopped;
          const unifiedLiveHeader =
            view === 'notebook' &&
            !showOnboarding &&
            (live || preparing || finishing);
          const liveCaptureAction = preparing ? (
            <button
              ref={rememberCancel}
              className="secondary-button"
              data-stops="start"
              disabled={capture.busy || !canCancelStart}
              onClick={() => {
                restoreStartFocus.current =
                  document.activeElement === cancelButton.current;
                if (startStep === 'unsent') {
                  startCancelled.current = true;
                  cancelQueuedStart.current();
                  setStartStep('cancelled');
                } else void capture.stop();
              }}
            >
              {cancelling ? 'Cancelling…' : 'Cancel start'}
            </button>
          ) : live || finishing ? (
            <EndSessionControl
              stopRef={rememberStop}
              disabled={stopDisabled}
              history={history}
              confirmRequested={stopRequested}
              onAsked={stopAsked}
              onEnd={() => {
                // Stop is disabled meanwhile, and WebKit then drops its focus.
                restoreStartFocus.current =
                  document.activeElement === stopButton.current;
                resuming.current = false;
                void capture.stop({ save: true });
              }}
            />
          ) : undefined;
          const showProcessingPanel =
            bridge.desktop &&
            view !== 'meetings' &&
            (live ||
              finishing ||
              (preparing &&
                (!!capture.state?.processor ||
                  !!capture.state?.issue ||
                  !!capture.state?.source?.mayBeCapturing ||
                  !!capture.error ||
                  capture.statusError)) ||
              !!capture.state?.source?.mayBeCapturing ||
              !!capture.state?.issue ||
              !!capture.error ||
              (capture.statusError && (live || preparing || finishing)));
          const hasUnifiedAlerts =
            unifiedLiveHeader &&
            !!(
              state.recording?.stopped ||
              state.recoveryCopy ||
              liveUnsavedText ||
              transcriptionStopText(state.transcription) ||
              applicationEndedText(state.sources) ||
              microphoneUnavailableText(state.sources) ||
              echoText(state.sources) ||
              transcriptionDropText(state.transcription) ||
              transcriptionLowText(state.transcription) ||
              transcriptionReconnectText(state.transcription)
            );
          return (
            <div
              className={unifiedLiveHeader ? 'live-header-shell' : undefined}
              onKeyDown={dropHeldPresses}
              onClickCapture={dropSecondPresses}
            >
              {unifiedLiveHeader ? (
                <div className="live-header-primary">
                  <section
                    className={`session-strip ${notebookStateClass} is-unified`}
                    aria-label="Session"
                  >
                    <div className="session-state">
                      <span
                        className={`status-dot ${
                          preparing
                            ? 'preparing'
                            : state.cuesPaused
                              ? 'paused'
                              : state.status
                        }`}
                      />
                      <div className="session-state-copy">
                        <div className="session-heading-row">
                          <h1 ref={sessionHeading} tabIndex={-1}>
                            {preparing
                              ? cancelling
                                ? 'Cancelling start'
                                : 'Preparing live session'
                              : finishing
                                ? 'Finishing live session'
                                : transcriptionEnded
                                  ? 'Live session ended'
                                  : state.cuesPaused
                                    ? 'Cues paused · session continues'
                                    : 'Live session in progress'}
                          </h1>
                          {(live || simulated) && !preparing && (
                            <span className="session-clock">
                              {clockTime(state.elapsedMs)}
                            </span>
                          )}
                          {live && state.recording?.on && (
                            <span className="session-recording">
                              <span
                                className="session-recording-dot"
                                aria-hidden="true"
                              />
                              Recording audio on {thisDevice(platform)}
                            </span>
                          )}
                        </div>
                        <p>
                          {preparing
                            ? state.recordAudio && !audioRefused
                              ? `Audio will be recorded on ${thisDevice(platform)} once started.`
                              : // The microphone row says how to cancel and the
                                // Cues panel says it is starting; the sources are
                                // not declared yet, so only this is certain.
                                'Audio is not recorded.'
                            : finishing
                              ? capture.state?.source?.mayBeCapturing &&
                                microphoneNotCapturing(microphone.state)
                                ? 'Ending live session. See Cue processing above.'
                                : 'Releasing microphone and finishing transcription…'
                              : transcriptionEnded
                                ? 'Transcription stopped; see the message below.'
                                : state.cuesPaused
                                  ? sourceApp
                                    ? 'App audio and transcript continue. Stop live session when done.'
                                    : 'Microphone and transcript continue. Stop live session when done.'
                                  : sourceApp
                                    ? `Audio from ${sourceApp}${audioKept}`
                                    : callAudioOnly(state.sources)
                                      ? CALL_AUDIO_ONLY_STATUS
                                      : `${heardStatus(state.sources)}${audioKept}`}
                        </p>
                        {state.live && state.meetingTitle && !preparing && (
                          <p className="session-hint">
                            Meeting: {state.meetingTitle}
                          </p>
                        )}
                        {turnTimer}
                      </div>
                    </div>
                    {!preparing && !finishing && live && (
                      <div className="session-actions">
                        {((calendarSnap?.agendaEnabled &&
                          calendarSnap.permission !== 'unavailable') ||
                          directCalendarStatus.accounts.length > 0) && (
                          <button
                            ref={scheduleGlanceTrigger}
                            type="button"
                            className="secondary-button live-glance-btn"
                            aria-expanded={scheduleGlanceOpen}
                            aria-controls="live-schedule-glance"
                            onClick={toggleScheduleGlance}
                          >
                            <Calendar size={14} aria-hidden="true" />
                            Schedule glance
                          </button>
                        )}
                        {!capture.state?.processor && !transcriptionEnded && (
                          <button
                            className="secondary-button"
                            disabled={busy}
                            title={
                              state.cuesPaused
                                ? 'Only new speech can raise a cue after resuming.'
                                : sourceApp
                                  ? 'Clear the current cue; application audio and transcript continue.'
                                  : 'Clear the current cue; microphone and transcript continue.'
                            }
                            onClick={toggleLiveCues}
                          >
                            {state.cuesPaused ? (
                              <Play size={15} />
                            ) : (
                              <Pause size={15} />
                            )}
                            {state.cuesPaused ? 'Resume cues' : 'Pause cues'}
                          </button>
                        )}
                      </div>
                    )}
                    {hasUnifiedAlerts && (
                      <div className="live-header-alerts">
                        {transcriptionStopText(state.transcription) && (
                          <div className="session-alert-row">
                            <p role="alert">
                              {transcriptionStopText(state.transcription)}
                            </p>
                            {(state.transcription?.stopped === 'auth' ||
                              state.transcription?.stopped ===
                                'key_unavailable') && (
                              <button
                                type="button"
                                className="secondary-button session-recovery-button"
                                onClick={() => openSettingsSection('providers')}
                              >
                                Open Settings
                              </button>
                            )}
                          </div>
                        )}
                        {applicationEndedText(state.sources) && (
                          <p className="live-header-alert-line" role="alert">
                            {applicationEndedText(state.sources)}
                          </p>
                        )}
                        {microphoneUnavailableText(state.sources) && (
                          <p className="live-header-alert-line" role="alert">
                            {microphoneUnavailableText(state.sources)}
                          </p>
                        )}
                        {echoText(state.sources) && (
                          <p className="live-header-notice-line">
                            {echoText(state.sources)}
                          </p>
                        )}
                        {transcriptionDropText(state.transcription) && (
                          <p className="live-header-notice-line" role="status">
                            {transcriptionDropText(state.transcription)}
                          </p>
                        )}
                        {recordingWarning}
                        {recoveryCopyWarning}
                        {liveUnsavedText && (
                          <p className="live-header-notice-line" role="status">
                            {liveUnsavedText}
                          </p>
                        )}
                        {transcriptionLowText(state.transcription) && (
                          <p className="live-header-notice-line">
                            {transcriptionLowText(state.transcription)}
                          </p>
                        )}
                        {transcriptionReconnectText(state.transcription) && (
                          <p className="live-header-notice-line" role="status">
                            {transcriptionReconnectText(state.transcription)}
                          </p>
                        )}
                      </div>
                    )}
                  </section>
                  {liveCaptureBar && (
                    <MicrophoneControl
                      microphone={microphone}
                      live={live || finishing}
                      preparing={preparing}
                      cancelling={cancelling}
                      unified
                      stopActionRef={rememberStop}
                      processingConfigured={!!capture.state?.processor}
                      processingApproved={!!capture.state?.approved}
                      sourceMayBeCapturing={
                        !!capture.state?.source?.mayBeCapturing
                      }
                      sourceSession={sourceApp}
                      sources={state?.sources}
                      transcription={transcription}
                      recording={!!state?.recording?.on}
                      history={history}
                      action={liveCaptureAction}
                    />
                  )}
                </div>
              ) : (
                (liveCaptureBar || micCheckBar) && (
                  <MicrophoneControl
                    microphone={microphone}
                    live={live || finishing}
                    preparing={preparing}
                    cancelling={cancelling}
                    compact={!liveCaptureBar}
                    stopActionRef={rememberStop}
                    processingConfigured={!!capture.state?.processor}
                    processingApproved={!!capture.state?.approved}
                    sourceMayBeCapturing={
                      !!capture.state?.source?.mayBeCapturing
                    }
                    sourceSession={sourceApp}
                    sources={state?.sources}
                    transcription={transcription}
                    recording={!!state?.recording?.on}
                    history={history}
                    action={liveCaptureAction}
                  />
                )
              )}
              {(preparing || live || finishing || view === 'settings') &&
                (capture.statusError || capture.error) && (
                  <div
                    className={`error-banner${unifiedLiveHeader ? ' is-inline-banner' : ''}`}
                    role="alert"
                  >
                    <span>
                      {capture.error ||
                        'Capture status is unavailable. Refresh it to use Stop or Cancel start.'}
                    </span>
                    {capture.statusError && (
                      <button
                        className="secondary-button"
                        onClick={capture.retryStatus}
                      >
                        Refresh capture status
                      </button>
                    )}
                  </div>
                )}
              {bridge.desktop && (
                <div
                  className={
                    unifiedLiveHeader
                      ? 'live-header-processing'
                      : 'notebook-processing'
                  }
                  hidden={!showProcessingPanel}
                >
                  <ProcessingControl
                    unified={unifiedLiveHeader}
                    hasCue={!!state?.cue}
                    liveList={
                      state?.liveList &&
                      state.live &&
                      state.status === 'running' &&
                      state.liveList.phase !== 'ended'
                        ? {
                            off: state.liveList.phase === 'off',
                            onToggle: async () => {
                              await bridge.command('set_live_list_off', {
                                off: state.liveList?.phase !== 'off',
                              });
                            },
                          }
                        : undefined
                    }
                    transcriptionProvider={
                      state?.transcription?.provider ??
                      liveStatus?.transcription
                    }
                    callAudioOnly={callAudioOnly(state?.sources)}
                    status={{
                      snapshot: capture.state,
                      failed: capture.statusError,
                      refresh: capture.refresh,
                    }}
                  />
                </div>
              )}
            </div>
          );
        })()}
        {error && (
          <div className="error-banner" role="alert">
            <span>{error}</span>
            <button
              className="icon-button"
              aria-label="Dismiss error"
              onClick={() => setError('')}
            >
              <X size={17} />
            </button>
          </div>
        )}

        {view === 'notebook' && showOnboarding && (
          <Onboarding
            canStartLive={
              !!liveStatus?.available &&
              !busy &&
              !startPending &&
              !micCheckActive
            }
            onSkip={skipOnboarding}
            onFinish={finishOnboarding}
            onStartLive={startFromOnboarding}
            onKeysChanged={refreshLiveStatus}
            transcription={liveStatus?.transcription}
            cueProvider={liveStatus?.cueProvider}
            liveUnavailableReason={
              liveStatus && !liveStatus.available
                ? (liveStatus.reason ?? 'Live transcription is unavailable.')
                : null
            }
          />
        )}

        {view === 'notebook' && !showOnboarding && (
          <div className={`notebook-body ${notebookStateClass}`}>
            <LiveReadingPosition
              session={live ? state.session : undefined}
              tab={tab}
              saved={readingPosition}
              onRestored={(panel) => {
                if (panel && panel === transcriptScrollRef.current)
                  lastTranscriptScrollHeightRef.current = panel.scrollHeight;
              }}
            />
            {!(live || preparing || finishing) && (
              <section
                className={`session-strip ${notebookStateClass}`}
                aria-label="Session"
                onKeyDown={dropHeldPresses}
                onClickCapture={dropSecondPresses}
              >
                <div className="session-state">
                  {/* A dot only while something runs; idle and ended have none. */}
                  {(live || simulated || preparing || finishing) && (
                    <span
                      className={`status-dot ${
                        preparing
                          ? 'preparing'
                          : state.cuesPaused
                            ? 'paused'
                            : state.status
                      }`}
                    />
                  )}
                  <div className="session-state-copy">
                    <div className="session-heading-row">
                      <h1 ref={sessionHeading} tabIndex={-1}>
                        {preparing
                          ? cancelling
                            ? 'Cancelling start'
                            : 'Preparing live session'
                          : finishing
                            ? 'Finishing live session'
                            : sessionLive
                              ? live
                                ? state.cuesPaused
                                  ? 'Cues paused · session continues'
                                  : 'Live session in progress'
                                : 'Live session ended'
                              : simulated
                                ? 'Simulated session'
                                : liveStatus?.available && !micCheckActive
                                  ? 'Ready for a meeting'
                                  : 'No session yet'}
                      </h1>
                      {isEnded && sessionHistory?.kept ? (
                        <>
                          <span
                            id="session-saved"
                            className="session-badge is-saved"
                          >
                            Saved
                          </span>
                          <span
                            id="session-saved-title"
                            className="session-ended-kept"
                          >
                            “{sessionHistory.kept.title}”
                          </span>
                        </>
                      ) : (
                        isEnded && (
                          <span className="session-badge">In memory</span>
                        )
                      )}
                    </div>
                    {isEnded && sessionHistory?.kept ? (
                      <>
                        {sessionHistory.kept.audioSaveError && (
                          <p className="live-header-notice-line" role="status">
                            {sessionHistory.kept.audioSaveError}
                          </p>
                        )}
                        {sessionHistory.kept.changed && (
                          <div className="session-ended-update">
                            <span>Meeting changed since save.</span>
                            <button
                              type="button"
                              className="secondary-button session-recovery-button"
                              disabled={endedUpdateBusy || returningHome}
                              onClick={() => void handleUpdateKeptSession()}
                            >
                              Update saved meeting
                            </button>
                          </div>
                        )}
                        {endedUpdateError && (
                          <p role="alert">{endedUpdateError}</p>
                        )}
                      </>
                    ) : (
                      (() => {
                        const statusLine = preparing
                          ? 'Starting…'
                          : finishing
                            ? capture.state?.source?.mayBeCapturing &&
                              microphoneNotCapturing(microphone.state)
                              ? 'Ending live session. See Cue processing above.'
                              : 'Releasing microphone and finishing transcription…'
                            : sessionLive
                              ? live
                                ? state.cuesPaused
                                  ? sourceApp
                                    ? 'App audio and transcript continue. Stop live session when done.'
                                    : 'Microphone and transcript continue. Stop live session when done.'
                                  : sourceApp
                                    ? `Audio from ${sourceApp}${audioKept}`
                                    : callAudioOnly(state.sources)
                                      ? CALL_AUDIO_ONLY_STATUS
                                      : `${heardStatus(state.sources)}${audioKept}`
                                : sessionHistory?.copyWaits
                                  ? `Not saved — a copy stays on ${thisDevice(platform)} until you save or discard it.`
                                  : 'Not saved — you can lose it if you start another session, return home or quit.'
                              : simulated
                                ? 'Fictional replay · nothing is captured'
                                : capture.state?.source?.mayBeCapturing
                                  ? 'No live session. Selected app audio may still be capturing; see Cue processing above.'
                                  : microphone.active &&
                                      !microphoneNotCapturing(microphone.state)
                                    ? microphone.state?.status === 'error'
                                      ? 'No live session. Releasing microphone; see above.'
                                      : 'No live session. Mic check is on; nothing is recorded or transcribed.'
                                    : liveStatus?.available
                                      ? null
                                      : liveStatus?.reason
                                        ? `Nothing is captured. ${liveStatus.reason}`
                                        : 'Nothing is captured.';
                        if (endedUnsavedText)
                          return (
                            <p
                              className="live-header-notice-line"
                              role="status"
                            >
                              {endedUnsavedText}
                            </p>
                          );
                        return statusLine ? <p>{statusLine}</p> : null;
                      })()
                    )}
                    {isReady && !simulated && !micCheckActive && endedEmpty && (
                      <p className="live-header-notice-line" role="status">
                        {endedEmpty}
                      </p>
                    )}
                    {readyDisclosure && cannotSaveBeforeStart(history) && (
                      <p className="live-header-notice-line" role="status">
                        {cannotSaveBeforeStart(history)}
                      </p>
                    )}
                    {isReady && !simulated && unreadSettings && (
                      <div className="session-alert-row">
                        <p className="live-header-notice-line" role="status">
                          {SETTINGS_UNREAD[unreadSettings]} Check them before
                          you start.
                        </p>
                        <button
                          type="button"
                          className="secondary-button session-recovery-button"
                          onClick={openSavedSettings}
                        >
                          Check settings
                        </button>
                      </div>
                    )}
                    {state.live && state.status === 'ended' && recordingWarning}
                    {readyDisclosure && (
                      <details className="session-details-disclosure session-ready-details">
                        <summary>
                          {recordingNotice && (
                            <span className="session-ready-recording">
                              {audioRefused
                                ? 'Audio won’t be recorded'
                                : 'Saves audio on Start'}
                            </span>
                          )}
                          <span className="session-ready-more">Details</span>
                        </summary>
                        <div className="session-details-body">
                          <p className="session-start-disclosure">
                            {startDisclosure(liveStatus)}
                          </p>
                          {platform?.os === 'macos' && !state.recordAudio && (
                            <p className="session-start-disclosure">
                              Audio recording off.
                            </p>
                          )}
                          {platformHint}
                          {processingDetails}
                        </div>
                      </details>
                    )}
                    {!readyDisclosure && isReady && platformHint}
                    {state.live && state.meetingTitle && !preparing && (
                      <p className="session-hint">
                        Meeting: {state.meetingTitle}
                      </p>
                    )}
                    {!state.live &&
                      !simulated &&
                      !preparing &&
                      !finishing &&
                      meetingTitle !== null && (
                        <div className="calendar-meeting-title">
                          <label htmlFor="pre-call-title">
                            Meeting title
                            {pendingTitleOrigin === 'agenda' && (
                              <span className="muted">
                                {' '}
                                · Prepared from{' '}
                                {preparedCalendarEvent?.sourceLabel ??
                                  'Apple Calendar'}
                              </span>
                            )}
                            {pendingTitleOrigin === 'manual' && (
                              <span className="muted"> · Custom title</span>
                            )}
                          </label>
                          <div className="calendar-meeting-title-row">
                            <input
                              ref={titleField}
                              id="pre-call-title"
                              type="text"
                              maxLength={120}
                              value={meetingTitle}
                              disabled={busy}
                              readOnly={!!hold}
                              aria-describedby={
                                hold ? 'fields-held' : undefined
                              }
                              // Renaming keeps the selected meeting and
                              // its notes; Clear or Ad-hoc session ends it.
                              onChange={(e) => {
                                if (opening.current > 0) return;
                                setPendingTitle(e.target.value, 'manual');
                              }}
                            />
                            <button
                              type="button"
                              className="secondary-button"
                              disabled={busy}
                              onClick={() => {
                                openCalendarMeeting(null, () =>
                                  setPendingTitle('', 'manual'),
                                );
                              }}
                            >
                              Clear
                            </button>
                            {(pendingTitleOrigin === 'agenda' ||
                              pendingTitleOrigin === 'manual') && (
                              <button
                                type="button"
                                className="text-button"
                                disabled={busy}
                                onClick={({ currentTarget }) => {
                                  // Leaves with the title it stands beside.
                                  const focused =
                                    document.activeElement === currentTarget;
                                  openCalendarMeeting(null, () => {
                                    setPendingTitle(null, null);
                                    if (focused) focusSessionHeading();
                                  });
                                }}
                              >
                                Ad-hoc session
                              </button>
                            )}
                          </div>
                        </div>
                      )}
                    {transcriptionStopText(state.transcription) && (
                      <div className="session-alert-row">
                        <p role="alert">
                          {transcriptionStopText(state.transcription)}
                        </p>
                        {(state.transcription?.stopped === 'auth' ||
                          state.transcription?.stopped ===
                            'key_unavailable') && (
                          <button
                            type="button"
                            className="secondary-button session-recovery-button"
                            onClick={() => setView('settings')}
                          >
                            Open Settings
                          </button>
                        )}
                      </div>
                    )}
                    {applicationEndedText(state.sources) && (
                      <p role="alert">{applicationEndedText(state.sources)}</p>
                    )}
                    {microphoneUnavailableText(state.sources) && (
                      <p role="alert">
                        {microphoneUnavailableText(state.sources)}
                      </p>
                    )}
                    {/* Said once through the notice region; the count is
                      not re-read as it grows. */}
                    {(isEnded
                      ? endedEchoText(state.sources)
                      : echoText(state.sources)) && (
                      <p className={isEnded ? 'session-ended-echo' : undefined}>
                        {isEnded
                          ? endedEchoText(state.sources)
                          : echoText(state.sources)}
                      </p>
                    )}
                    {isEnded && confirmReturnHome && (
                      <div
                        id="return-home-confirm"
                        className="return-home-confirm"
                        role="group"
                        aria-labelledby="return-home-title"
                        aria-describedby="return-home-detail"
                        onKeyDown={(event) => {
                          if (event.key === 'Escape') {
                            event.stopPropagation();
                            cancelReturnHome();
                          }
                        }}
                      >
                        <p id="return-home-title" className="end-session-title">
                          {leaving.title}
                        </p>
                        <p
                          id="return-home-detail"
                          className="end-session-detail"
                        >
                          {leaving.detail}
                        </p>
                        <div className="end-session-actions">
                          <button
                            id="return-home-stay"
                            ref={returnHomeStayButton}
                            type="button"
                            className="secondary-button"
                            disabled={returningHome}
                            onClick={cancelReturnHome}
                          >
                            Stay
                          </button>
                          {leaving.save && (
                            <button
                              type="button"
                              className="primary-button"
                              disabled={returningHome || endedUpdateBusy}
                              onClick={() =>
                                void executeReturnToNotebookHome('save')
                              }
                            >
                              Save &amp; return home
                            </button>
                          )}
                          <button
                            type="button"
                            className="secondary-button end-session-end"
                            disabled={returningHome || endedUpdateBusy}
                            onClick={() =>
                              void executeReturnToNotebookHome('discard')
                            }
                          >
                            {leaving.discard}
                          </button>
                        </div>
                      </div>
                    )}
                    {transcriptionDropText(state.transcription) && (
                      <p role="status">
                        {transcriptionDropText(state.transcription)}
                      </p>
                    )}
                    {/* Changes each minute: said once, through the notice
                      region, when it first appears. */}
                    {transcriptionLowText(state.transcription) && (
                      <p>{transcriptionLowText(state.transcription)}</p>
                    )}
                    {transcriptionReconnectText(state.transcription) && (
                      <p role="status">
                        {transcriptionReconnectText(state.transcription)}
                      </p>
                    )}
                  </div>
                </div>
                <div className="session-actions">
                  {(live || simulated) && !preparing && (
                    <span className="session-clock">
                      {clockTime(state.elapsedMs)}
                    </span>
                  )}
                  {!preparing &&
                    !finishing &&
                    live &&
                    !capture.state?.processor && (
                      <button
                        className="secondary-button"
                        disabled={busy}
                        title={
                          state.cuesPaused
                            ? 'Only new speech can raise a cue after resuming.'
                            : sourceApp
                              ? 'Clear the current cue; application audio and transcript continue.'
                              : 'Clear the current cue; microphone and transcript continue.'
                        }
                        onClick={toggleLiveCues}
                      >
                        {state.cuesPaused ? (
                          <Play size={15} />
                        ) : (
                          <Pause size={15} />
                        )}
                        {state.cuesPaused ? 'Resume cues' : 'Pause cues'}
                      </button>
                    )}
                  {!preparing && !finishing && !live && !simulated && (
                    <div className="session-start-group">
                      <div className="session-start-buttons">
                        {isEnded && sessionHistory?.kept && (
                          <button
                            ref={openKeptButton}
                            type="button"
                            className={
                              // That question has a main button of its own.
                              confirmReturnHome && leaving.save
                                ? 'secondary-button'
                                : 'primary-button'
                            }
                            aria-describedby="session-saved session-saved-title"
                            onClick={() =>
                              openKeptMeeting(sessionHistory.kept!.id)
                            }
                          >
                            <History size={16} aria-hidden="true" />
                            Open in Meetings
                          </button>
                        )}
                        {isEnded && showExport && (
                          <button
                            ref={exportButton}
                            type="button"
                            className={`${endedMain === 'export' ? 'primary-button' : 'secondary-button'} export-button`}
                            {...heldButton}
                            onClick={whenFree(prepareExport)}
                            disabled={!canExport}
                          >
                            <ArrowUpRight size={16} aria-hidden="true" />
                            {exportLabel}
                          </button>
                        )}
                        {/* Resume and Start wrap together. */}
                        <div className="session-start-pair">
                          {canResume && (
                            <button
                              ref={resumeButton}
                              type="button"
                              className="secondary-button"
                              disabled={busy || startPending || micCheckActive}
                              aria-describedby={`${startWaits ? 'start-waits ' : ''}resume-meeting-summary resume-meeting-help`}
                              data-starts
                              onClick={resumeLive}
                            >
                              <RotateCcw size={15} aria-hidden="true" />
                              Resume this meeting
                            </button>
                          )}
                          {liveStatus?.available ? (
                            <button
                              // One primary Start at a time: while a calendar
                              // meeting is open in the agenda, its own Start is
                              // the primary one; this starts the same meeting.
                              // After a call, that call comes first.
                              className={
                                preparedCalendarEvent || isEnded
                                  ? 'secondary-button'
                                  : 'primary-button'
                              }
                              ref={startButton}
                              disabled={busy || startPending || micCheckActive}
                              aria-describedby={
                                startWaits ? 'start-waits' : undefined
                              }
                              data-starts
                              onClick={startLive}
                            >
                              <Play size={15} />
                              Start live session
                            </button>
                          ) : (
                            bridge.desktop &&
                            isReady &&
                            keysAvailable && (
                              <button
                                type="button"
                                className="secondary-button"
                                onClick={() => setView('settings')}
                              >
                                <Settings size={15} aria-hidden="true" />
                                Configure keys
                              </button>
                            )
                          )}
                        </div>
                      </div>
                      {startWaits && (
                        <p
                          id="start-waits"
                          className="session-start-disclosure"
                        >
                          Start is available once the microphone check stops.
                        </p>
                      )}
                      {isEnded &&
                        endedStartSummary(
                          liveStatus,
                          canResume,
                          !!sessionHistory?.kept,
                        ) && (
                          <p
                            id="resume-meeting-summary"
                            className="session-start-disclosure"
                          >
                            {endedStartSummary(
                              liveStatus,
                              canResume,
                              !!sessionHistory?.kept,
                            )}
                          </p>
                        )}
                      {isEnded &&
                        liveStatus?.available &&
                        platform?.os === 'macos' &&
                        state.recording && (
                          <p className="session-start-disclosure">
                            {state.recording.on
                              ? 'Recording audio on this Mac.'
                              : state.recording.captured === false
                                ? 'Audio was not recorded.'
                                : 'Recording stopped.'}
                          </p>
                        )}
                      {isEnded && (canResume || liveStatus?.available) && (
                        <details className="session-details-disclosure">
                          <summary>Session details</summary>
                          <div className="session-details-body">
                            {canResume && (
                              <p
                                id="resume-meeting-help"
                                className="session-start-disclosure"
                              >
                                {resumeMeetingHelp}
                              </p>
                            )}
                            {processingDetails}
                          </div>
                        </details>
                      )}
                    </div>
                  )}
                </div>
              </section>
            )}

            {/* What needs an answer comes first, also for the keyboard and a
              screen reader: directly under the session, before the notes card
              and the calendar. */}
            <div className="ended-outcomes">
              <KeepInHistory
                snapshot={state}
                historyRevision={historyRevision}
                declined={keepDeclined}
                keepButton={keepButton}
                onKept={() => {
                  setConfirmReturnHome(false);
                  setHistoryRevision((r) => r + 1);
                }}
                onJustKept={() => {
                  focusEndedMain.current = true;
                }}
                onDeclined={(session) => {
                  setKeepDeclined(session);
                  sessionHeading.current?.focus();
                }}
                onDiscard={(trigger) => {
                  setConfirmNewSession(false);
                  returnHomeTrigger.current = trigger;
                  setConfirmReturnHome(true);
                }}
                onStatus={(next, failed) => {
                  setHistoryRead(!!next || !!failed);
                  if (
                    next &&
                    next.session === sessionHistory?.session &&
                    sourceId &&
                    !next.kept
                  )
                    removeFollowUp();
                  setSessionHistory(next);
                }}
              />
              <RecoveryOffer
                historyRevision={historyRevision}
                main={!isEnded}
                onAnswered={() => setHistoryRevision((r) => r + 1)}
                onLast={() => sessionHeading.current?.focus()}
              />
              <MeetingNotes
                snapshot={state}
                openPlanTrigger={notesPlanTrigger}
                followUp={followUp}
                onCitation={(line, origin) => {
                  setFindText('');
                  showCitation(line, origin, 'followUp');
                }}
              />
            </div>

            {live && !preparing && !finishing && scheduleGlanceOpen && (
              <LiveScheduleGlance
                id="live-schedule-glance"
                snapshot={calendarSnap}
                directStatus={directCalendarStatus}
                open={scheduleGlanceOpen}
                busy={calendarBusy}
                error={calendarError}
                nowEpochS={nowEpochS}
                onClose={closeScheduleGlance}
                onRefresh={refreshAgendaNow}
                onSyncDirectAccounts={handleSyncAllDirectAccounts}
                onOpenSettings={openCalendarSettingsSection}
                onOpenSystemSettings={openSystemCalendarSettings}
              />
            )}

            {isReady && !simulated && !micCheckActive && (
              <CalendarAgenda
                snapshot={calendarSnap}
                directStatus={directCalendarStatus}
                directBackendRegistered={directBackendRegistered}
                busy={calendarBusy}
                error={calendarError}
                preparedKey={preparedCalendarEvent?.occurrenceKey ?? null}
                nowEpochS={nowEpochS}
                onEnable={enableCalendarAgenda}
                onRefresh={refreshAgendaNow}
                onSyncDirectAccounts={handleSyncAllDirectAccounts}
                onOpenSettings={openCalendarSettingsSection}
                onOpenDirectCalendars={openDirectCalendarsSection}
                onOpenSystemSettings={openSystemCalendarSettings}
                onPrepare={prepareCalendarMeeting}
                onClearPrepared={clearPreparedMeeting}
                preparedStart={
                  liveStatus?.available && !live && !preparing && !finishing
                    ? {
                        onStart: startLive,
                        disabled: busy || startPending,
                      }
                    : undefined
                }
                onJoin={joinCalendarMeeting}
                preparedInMemory={preparedInMemory(history)}
                loadMarkers={
                  bridge.desktop ? preparedMeetingMarkers : undefined
                }
                markersRevision={preparedMarkersRevision}
                priorContext={
                  preparedCalendarEvent
                    ? {
                        count: contextItems.filter(
                          (item) =>
                            item.provider === 'history' &&
                            sameMeetingTitle(
                              item.title,
                              preparedCalendarEvent.title,
                            ),
                        ).length,
                        onReview: reviewPriorContext,
                      }
                    : undefined
                }
              />
            )}

            <div
              className={`notebook-grid${splitContent ? ' is-split' : ''}${isReady ? ' is-ready-grid' : isEnded ? ' is-ended-grid' : ' is-live-grid'}`}
              ref={measureGrid}
              style={
                splitContent
                  ? {
                      gridTemplateColumns: `${notesWidth}px 28px minmax(0, 1fr)`,
                    }
                  : undefined
              }
            >
              <section
                className="editor-section"
                id="meeting-editor"
                onKeyDown={dropHeldPresses}
              >
                <div className="editor-heading">
                  <div
                    className="tabs"
                    role="tablist"
                    aria-label="Meeting content"
                    onKeyDown={(e) => {
                      const tabs = ['notes', 'transcript', 'ask'] as const;
                      const next =
                        e.key === 'Home'
                          ? tabs[0]
                          : e.key === 'End'
                            ? tabs[2]
                            : e.key === 'ArrowRight'
                              ? tabs[(tabs.indexOf(tab) + 1) % 3]
                              : e.key === 'ArrowLeft'
                                ? tabs[(tabs.indexOf(tab) + 2) % 3]
                                : null;
                      if (!next) return;
                      e.preventDefault();
                      setTab(next);
                      document.getElementById(`${next}-tab`)?.focus();
                    }}
                  >
                    <button
                      role="tab"
                      aria-selected={tab === 'notes'}
                      aria-controls="notes-panel"
                      id="notes-tab"
                      tabIndex={tab === 'notes' ? 0 : -1}
                      onClick={() => setTab('notes')}
                    >
                      <FileText size={16} aria-hidden="true" />
                      <span className="tab-label">Notes</span>
                    </button>
                    <button
                      ref={transcriptTab}
                      role="tab"
                      aria-selected={tab === 'transcript'}
                      aria-controls="transcript-panel"
                      id="transcript-tab"
                      tabIndex={tab === 'transcript' ? 0 : -1}
                      onClick={() => setTab('transcript')}
                    >
                      <MessageCircle size={16} aria-hidden="true" />
                      <span className="tab-label">
                        Transcript{' '}
                        <span className="tab-count">
                          {state.transcript.length}
                        </span>
                      </span>
                    </button>
                    <button
                      role="tab"
                      id="ask-tab"
                      aria-controls="ask-panel"
                      aria-selected={tab === 'ask'}
                      tabIndex={tab === 'ask' ? 0 : -1}
                      onClick={() => {
                        setJump(null);
                        setTab('ask');
                      }}
                    >
                      <MessageSquareText size={16} aria-hidden="true" />
                      <span className="tab-label">Ask</span>
                    </button>
                  </div>
                </div>
                {tab === 'transcript' && (
                  <NameSpeakers
                    key={state.session}
                    lines={liveTranscript}
                    names={state.speakerNames}
                    merges={state.speakerMerges}
                    title={state.meetingTitle ?? meetingTitle}
                    busy={busy}
                    rename={async (speakerId, name) => {
                      await bridge.command('rename_speaker', {
                        session: state.session,
                        speakerId,
                        name,
                      });
                    }}
                  />
                )}
                {tab === 'ask' ? (
                  <div id="ask-panel" role="tabpanel" aria-labelledby="ask-tab">
                    <SessionAsk
                      snapshot={state}
                      onScreensRemoved={() =>
                        setHistoryRevision((count) => count + 1)
                      }
                      onCitation={(id) => showCitation(id)}
                      onViewTranscript={() => {
                        setTab('transcript');
                        setPanelFocus({ panel: 'transcript', seq: Date.now() });
                      }}
                      onWriteNotes={
                        state.status === 'ended'
                          ? () => setNotesPlanTrigger((count) => count + 1)
                          : undefined
                      }
                    />
                  </div>
                ) : tab === 'notes' ? (
                  <div
                    id="notes-panel"
                    role="tabpanel"
                    aria-labelledby="notes-tab"
                  >
                    <label className="visually-hidden" htmlFor="meeting-notes">
                      Meeting notes
                    </label>
                    <textarea
                      ref={notesEditor}
                      id="meeting-notes"
                      className="note-editor"
                      placeholder="What would you like to remember?"
                      value={unsaved.notes?.text ?? notes}
                      readOnly={!!hold || unsaved.notes !== undefined}
                      aria-describedby={
                        hold
                          ? 'fields-held'
                          : unsaved.notes !== undefined
                            ? 'notes-unsaved'
                            : undefined
                      }
                      maxLength={20_000}
                      onChange={(e) => {
                        // A key pressed just before the field turned read-only.
                        if (held()) return;
                        const value = e.target.value;
                        setNotes(value);
                        engineNotes.current = value;
                        void bridge
                          .command('update_notes', {
                            notes: value,
                            text: shownText.current ?? 0,
                          })
                          .catch(notesNotSaved);
                      }}
                    />
                    {unsaved.notes !== undefined && (
                      <UnsavedText
                        id="notes-unsaved"
                        field="notes"
                        from={unsaved.notes.from}
                        text={unsaved.notes.text}
                        inSession={sessionLive}
                        onShowCurrent={() => showCurrent('notes')}
                      />
                    )}
                    <div className="editor-footer">
                      <span className="editor-footer-label">
                        {holdNoticed
                          ? hold
                          : unsaved.notes !== undefined
                            ? 'Not saved'
                            : preparedCalendarEvent && !sessionLive
                              ? 'Kept for this meeting'
                              : 'Working copy'}
                      </span>
                      <div className="editor-footer-actions">
                        <span>
                          {(
                            unsaved.notes?.text ?? notes
                          ).length.toLocaleString()}{' '}
                          / 20,000
                        </span>
                        {!isEnded && showExport && (
                          <button
                            ref={exportButton}
                            type="button"
                            className="secondary-button notebook-export"
                            {...heldButton}
                            onClick={whenFree(prepareExport)}
                            disabled={!canExport}
                          >
                            <ArrowUpRight size={15} aria-hidden="true" />
                            {exportLabel}
                          </button>
                        )}
                        <button
                          type="button"
                          className={`dictation-button${notesDictating ? ' is-listening' : ''}`}
                          aria-label={
                            notesDictating ? 'Stop dictating' : 'Dictate note'
                          }
                          aria-pressed={notesDictating}
                          aria-describedby={
                            notesDictationBlock?.visibleHint
                              ? 'notes-dictation-hint'
                              : undefined
                          }
                          disabled={
                            notesDictating
                              ? dictation.busy
                              : !!notesDictationBlock
                          }
                          title={
                            notesDictating
                              ? 'Stop dictating'
                              : (notesDictationBlock?.reason ?? 'Dictate note')
                          }
                          {...heldButton}
                          {...(notesDictating
                            ? { 'data-stops': 'start' }
                            : { 'data-starts': true })}
                          onClick={(event) => {
                            dropSecondPress(event.nativeEvent);
                            whenFree(() => toggleDictation('notes'))();
                          }}
                        >
                          {notesDictating ? (
                            <Square size={14} aria-hidden="true" />
                          ) : (
                            <Mic size={16} aria-hidden="true" />
                          )}
                        </button>
                      </div>
                    </div>
                    {notesDictationFeedback && (
                      <p
                        className={
                          notesDictationFeedback.kind === 'error'
                            ? 'dictation-error'
                            : 'dictation-status'
                        }
                        role={
                          notesDictationFeedback.kind === 'error'
                            ? 'alert'
                            : 'status'
                        }
                      >
                        {notesDictationFeedback.kind === 'status' &&
                          notesDictating && (
                            <span
                              className="dictation-dot"
                              aria-hidden="true"
                            />
                          )}
                        {notesDictationFeedback.text}
                      </p>
                    )}
                    {!notesDictationFeedback &&
                      notesDictationBlock?.visibleHint && (
                        <p
                          id="notes-dictation-hint"
                          className="small muted dictation-hint"
                        >
                          {notesDictationBlock.reason}
                        </p>
                      )}
                  </div>
                ) : selectingLines ? (
                  <div
                    key="selecting"
                    id="transcript-panel"
                    role="tabpanel"
                    aria-labelledby="transcript-tab"
                    className="transcript transcript-scroll"
                  >
                    <SelectedLinesAsk
                      source={{ kind: 'current', session: state.session }}
                      rows={transcriptRows(state, showEchoes)}
                      rowElement={liveLineElement}
                      ended={state.status === 'ended'}
                      place={selectingLines.place}
                      onClose={(leaving) => {
                        leavingLines.current = leaving;
                        setSelecting(null);
                      }}
                    />
                  </div>
                ) : (
                  <div
                    ref={transcriptScrollRef}
                    id="transcript-panel"
                    role="tabpanel"
                    aria-labelledby="transcript-tab"
                    tabIndex={0}
                    className="transcript transcript-scroll"
                    onScroll={handleTranscriptScroll}
                  >
                    {canFind && (
                      <div className="live-find">
                        <div className="transcript-search">
                          <Search size={16} aria-hidden="true" />
                          <input
                            maxLength={250}
                            ref={findInput}
                            type="search"
                            aria-label="Find in live transcript"
                            placeholder="Find in transcript"
                            value={findText}
                            onChange={(event) => {
                              const text = event.currentTarget.value;
                              setMarkJump(null);
                              setSelectedMatch(null);
                              if (!text) jumpToLatestTranscript();
                              else setFindText(text);
                            }}
                            onKeyDown={(event) => {
                              if (event.nativeEvent.isComposing) return;
                              if (event.key === 'Escape' && findText) {
                                event.preventDefault();
                                event.stopPropagation();
                                jumpToLatestTranscript();
                              } else if (
                                event.key === 'Enter' &&
                                matches.length
                              ) {
                                event.preventDefault();
                                moveMatch(event.shiftKey ? -1 : 1);
                              }
                            }}
                          />
                        </div>
                        {!findText && selectLines}
                        {!findText && glossary.controls}
                        <TranscriptCatchUp
                          key={state.session}
                          snapshot={state}
                          searching={!!findText}
                          backToLive={() => {
                            jumpToLatestTranscript();
                            transcriptScrollRef.current?.scrollIntoView({
                              block: 'nearest',
                            });
                          }}
                          marked={marks.marked}
                          toggle={marks.toggle}
                          jump={(id) => {
                            findAnchor.current = null;
                            setFindText('');
                            setSelectedMatch(null);
                            setMarkJump({ id });
                          }}
                        />
                        {query && (
                          <>
                            <span className="small muted" role="status">
                              {matches.length
                                ? `${matchIndex + 1} of ${matches.length}`
                                : 'No matches'}
                            </span>
                            <span className="live-find-steps">
                              <button
                                type="button"
                                className="text-button"
                                data-steps
                                disabled={matches.length < 2}
                                onClick={() => moveMatch(-1)}
                              >
                                Previous
                              </button>
                              <button
                                type="button"
                                className="text-button"
                                data-steps
                                disabled={matches.length < 2}
                                onClick={() => moveMatch(1)}
                              >
                                Next
                              </button>
                            </span>
                          </>
                        )}
                        {reading && (
                          <button
                            type="button"
                            className="text-button"
                            onClick={(event) => {
                              dropSecondPress(event.nativeEvent);
                              jumpToLatestTranscript();
                              findInput.current?.focus({
                                preventScroll: true,
                              });
                            }}
                          >
                            Back to live
                          </button>
                        )}
                      </div>
                    )}
                    {speakerSuggestions.error && (
                      <p className="muted small" role="status">
                        {speakerSuggestions.error}{' '}
                        <button
                          type="button"
                          className="text-button"
                          onClick={speakerSuggestions.retry}
                        >
                          Retry name suggestions
                        </button>
                      </p>
                    )}
                    {(canReturn ||
                      state.transcript.length > 0 ||
                      sessionLive ||
                      simulated ||
                      (state.shownCues?.length ?? 0) > 0) && (
                      <div className="transcript-toolbar">
                        {(sessionLive || simulated) && (
                          <p className="muted small">
                            {sessionLive
                              ? (sourcesHeading(
                                  state.sources,
                                  transcription,
                                  state.transcript.some(
                                    (segment) =>
                                      segment.speakerId !== undefined,
                                  ),
                                ) ??
                                (sourceApp
                                  ? `Audio from ${sourceApp} · ${transcribedWhere(transcription)}`
                                  : `Your microphone · ${transcribedWhere(transcription)}`))
                              : 'Fictional replay · not from microphone audio'}
                          </p>
                        )}
                        {(canReturn ||
                          state.transcript.length > 0 ||
                          (state.shownCues?.length ?? 0) > 0) && (
                          <div className="transcript-toolbar-actions">
                            {(state.shownCues?.length ?? 0) > 0 && (
                              <button
                                type="button"
                                className="transcript-cues-toggle"
                                aria-pressed={showInlineCues}
                                onClick={() =>
                                  setShowInlineCues((open) => !open)
                                }
                              >
                                Show cues ({state.shownCues!.length})
                              </button>
                            )}
                            {canReturn && (
                              <button
                                type="button"
                                className="text-button transcript-return"
                                onFocus={(event) =>
                                  revealCitationReturn(event.currentTarget)
                                }
                                onClick={() => {
                                  setJump(null);
                                  if (backToFollowUp) {
                                    activeJump.source?.focus();
                                    activeJump.source?.scrollIntoView({
                                      block: 'center',
                                    });
                                    return;
                                  }
                                  if (backToNotes) {
                                    setTab('notes');
                                    // The live list stays mounted beside the tabs.
                                    // A replacement citation has a new keyed button.
                                    const source = activeJump.source;
                                    const target = source?.isConnected
                                      ? source
                                      : document.getElementById('notes-tab');
                                    target?.focus();
                                    return;
                                  }
                                  setTab('ask');
                                  setPanelFocus({
                                    panel: 'ask',
                                    seq: Date.now(),
                                  });
                                }}
                              >
                                <CornerUpLeft size={14} aria-hidden="true" />
                                {backToFollowUp
                                  ? 'Back to follow-up'
                                  : backToNotes
                                    ? 'Back to Notes'
                                    : 'Back to Ask'}
                              </button>
                            )}
                            {state.transcript.length > 0 && (
                              <button
                                type="button"
                                className="text-button"
                                onClick={() => {
                                  jumpToLatestTranscript();
                                  const latest = state.transcript.at(-1);
                                  const element =
                                    latest &&
                                    document.getElementById(
                                      `transcript-line-${latest.id}`,
                                    );
                                  if (element) {
                                    element.focus();
                                    element.scrollIntoView({
                                      block: 'nearest',
                                    });
                                  }
                                }}
                              >
                                Jump to latest line
                              </button>
                            )}
                            {!canFind && selectLines}
                            {state.transcript.length > 0 && (
                              <button
                                type="button"
                                className="text-button"
                                onClick={() => {
                                  setJump(null);
                                  setTab('ask');
                                  setPanelFocus({
                                    panel: 'ask',
                                    seq: Date.now(),
                                  });
                                }}
                              >
                                <MessageSquareText
                                  size={14}
                                  aria-hidden="true"
                                />
                                Ask about transcript
                              </button>
                            )}
                          </div>
                        )}
                      </div>
                    )}
                    {(() => {
                      const allLines = transcriptLines(state);
                      const echoCount = allLines.filter(
                        ({ echo }) => echo && !echo.kept,
                      ).length;
                      const visibleLines = showEchoes
                        ? allLines
                        : allLines.filter(visibleTranscriptLine);
                      const heardSpeakers = allLines.flatMap(({ segment }) =>
                        segment.speakerId !== undefined
                          ? [segment.speakerId]
                          : [],
                      );
                      const groupedTurns = groupTranscriptTurns(
                        visibleLines.map(
                          ({
                            segment,
                            echo,
                          }): GroupableLine & {
                            segment: Segment;
                            echo?: EchoLine;
                          } => ({
                            id: segment.id,
                            atMs: segment.atMs,
                            text: segment.text,
                            speaker:
                              segment.speakerId !== undefined &&
                              state.speakerMerges?.[segment.speakerId] !==
                                undefined
                                ? speakerLabel(
                                    segment.speakerId,
                                    state.speakerNames,
                                    state.speakerMerges,
                                  )
                                : segment.speaker,
                            speakerId:
                              segment.speakerId !== undefined
                                ? mergedSpeaker(
                                    segment.speakerId,
                                    state.speakerMerges,
                                  )
                                : undefined,
                            isEcho: !!(echo && !echo.kept),
                            partial: segment.partial,
                            segment,
                            echo,
                          }),
                        ),
                      );
                      const inlineCues = showInlineCues
                        ? (state.shownCues ?? [])
                        : [];
                      const interleavedEntries = interleaveTranscriptCues(
                        groupedTurns,
                        inlineCues,
                      );
                      return (
                        <>
                          <TranscriptEchoToggle
                            panel={transcriptScrollRef}
                            readingEarlier={
                              !!canFind &&
                              transcriptPaused &&
                              !reading &&
                              !citation &&
                              !glossary.lookingUp
                            }
                            count={echoCount}
                            open={showEchoes}
                            onToggle={() => setShowEchoes((open) => !open)}
                          />
                          {interleavedEntries.length ? (
                            // Line IDs start again in each session. A line kept
                            // from the last one would keep its focus.
                            <Fragment key={state.session}>
                              {interleavedEntries.map((entry) => {
                                if (entry.kind === 'cue') {
                                  return (
                                    <TranscriptInlineCue
                                      key={`notebook-inline-cue-${entry.cueIndex}`}
                                      cue={entry.cue}
                                    />
                                  );
                                }
                                const turn = entry.item;
                                if (turn.isEcho) {
                                  const { segment } = turn.lines[0];
                                  return (
                                    <article
                                      ref={keepTranscriptFocus}
                                      className={`transcript-segment is-echo${citedLine === segment.id ? ' is-cited' : ''}`}
                                      key={segment.id}
                                      id={`transcript-line-${segment.id}`}
                                      tabIndex={-1}
                                    >
                                      <div className="transcript-segment-head">
                                        <strong>{segment.speaker}</strong>
                                        <time>{clockTime(segment.atMs)}</time>
                                        <span className="transcript-echo-label">
                                          Likely an echo of Them · not used for
                                          cues
                                        </span>
                                      </div>
                                      <p>{renderLineText(segment)}</p>
                                      <div
                                        className="transcript-echo-actions"
                                        // The next echo's buttons come under
                                        // the pointer.
                                        onClickCapture={dropSecondPresses}
                                      >
                                        <button
                                          className="secondary-button"
                                          disabled={busy}
                                          onClick={(event) => {
                                            // Keep keyboard focus on the row while busy disables the button.
                                            if (
                                              event.currentTarget ===
                                              document.activeElement
                                            )
                                              event.currentTarget
                                                .closest('article')
                                                ?.focus({
                                                  preventScroll: true,
                                                });
                                            void run(() =>
                                              bridge.command(
                                                'resolve_echo_line',
                                                {
                                                  id: segment.id,
                                                  keep: true,
                                                },
                                              ),
                                            );
                                          }}
                                        >
                                          It was me
                                        </button>
                                        <button
                                          className="secondary-button transcript-echo-remove"
                                          disabled={busy}
                                          onClick={(event) => {
                                            // Keep keyboard focus on the row while busy disables the button.
                                            if (
                                              event.currentTarget ===
                                              document.activeElement
                                            )
                                              event.currentTarget
                                                .closest('article')
                                                ?.focus({
                                                  preventScroll: true,
                                                });
                                            void run(() =>
                                              bridge.command(
                                                'resolve_echo_line',
                                                {
                                                  id: segment.id,
                                                  keep: false,
                                                },
                                              ),
                                            );
                                          }}
                                        >
                                          Remove
                                        </button>
                                      </div>
                                    </article>
                                  );
                                }
                                const displaySpeaker =
                                  turn.speakerId !== undefined
                                    ? (state.speakerNames?.[turn.speakerId] ??
                                      turn.speaker)
                                    : turn.speaker;
                                const mergeOptions =
                                  turn.speakerId !== undefined
                                    ? speakerMergeOptions(
                                        turn.speakerId,
                                        heardSpeakers,
                                        state.speakerNames,
                                        state.speakerMerges,
                                      )
                                    : null;
                                return (
                                  <article
                                    className="transcript-segment"
                                    key={turn.id}
                                  >
                                    <div className="transcript-segment-head">
                                      {turn.speakerId !== undefined ? (
                                        <SpeakerChip
                                          speakerId={turn.speakerId}
                                          label={displaySpeaker}
                                          quickLabels={speakerQuickLabels(
                                            state.meetingTitle ?? meetingTitle,
                                            displaySpeaker,
                                          )}
                                          disabled={busy}
                                          isEditing={
                                            editingSpeaker?.key === turn.id &&
                                            editingSpeaker.speakerId ===
                                              turn.speakerId
                                          }
                                          onStartEdit={() =>
                                            setEditingSpeaker({
                                              key: turn.id,
                                              speakerId: turn.speakerId!,
                                            })
                                          }
                                          onCancelEdit={() =>
                                            setEditingSpeaker(null)
                                          }
                                          onRename={async (speakerId, name) => {
                                            await bridge.command(
                                              'rename_speaker',
                                              {
                                                session: state.session,
                                                speakerId,
                                                name,
                                              },
                                            );
                                            setEditingSpeaker(null);
                                          }}
                                          mergeTargets={mergeOptions?.targets}
                                          joinedSpeakers={mergeOptions?.joined}
                                          onMerge={async (
                                            speakerId,
                                            intoSpeakerId,
                                          ) => {
                                            await bridge.command(
                                              'merge_speaker',
                                              {
                                                session: state.session,
                                                speakerId,
                                                intoSpeakerId,
                                              },
                                            );
                                            setEditingSpeaker(null);
                                          }}
                                          onSplit={async (speakerId) => {
                                            await bridge.command(
                                              'unmerge_speaker',
                                              {
                                                session: state.session,
                                                speakerId,
                                              },
                                            );
                                            setEditingSpeaker(null);
                                          }}
                                        />
                                      ) : (
                                        <strong>
                                          {displaySpeaker || 'Unknown speaker'}
                                        </strong>
                                      )}
                                      <time>
                                        {formatTurnTime(
                                          turn.startAtMs,
                                          turn.endAtMs,
                                        )}
                                      </time>
                                    </div>
                                    <div className="transcript-turn-body">
                                      {turn.paragraphs.map(
                                        (paragraph, pIndex) => (
                                          <p
                                            key={paragraph[0].id}
                                            className="transcript-paragraph"
                                            data-paragraph-index={pIndex}
                                          >
                                            {paragraph.map(
                                              ({ segment }, lIndex) => {
                                                const isCited =
                                                  citedLine === segment.id;
                                                return (
                                                  <Fragment key={segment.id}>
                                                    {lIndex > 0 ? ' ' : null}
                                                    <span
                                                      ref={keepTranscriptFocus}
                                                      id={`transcript-line-${segment.id}`}
                                                      className={`transcript-line${isCited ? ' is-cited' : ''}${segment.partial ? ' is-partial' : ''}`}
                                                      tabIndex={-1}
                                                      data-line-id={segment.id}
                                                      data-at-ms={segment.atMs}
                                                      title={clockTime(
                                                        segment.atMs,
                                                      )}
                                                    >
                                                      {isCited && (
                                                        <time className="transcript-line-cited-time">
                                                          {clockTime(
                                                            segment.atMs,
                                                          )}
                                                        </time>
                                                      )}
                                                      {renderLineText(segment)}
                                                      {canFind &&
                                                        !findText &&
                                                        glossary.lineButton(
                                                          segment,
                                                        )}
                                                      {canFind &&
                                                        !segment.partial && (
                                                          <MarkLine
                                                            line={segment}
                                                            pressed={marks.selected.has(
                                                              segment.id,
                                                            )}
                                                            toggle={
                                                              marks.toggle
                                                            }
                                                          />
                                                        )}
                                                    </span>
                                                  </Fragment>
                                                );
                                              },
                                            )}
                                          </p>
                                        ),
                                      )}
                                    </div>
                                    {speakerSuggestions.proposals
                                      .filter((proposal) =>
                                        turn.lines.some(
                                          ({ segment }) =>
                                            segment.id ===
                                            proposal.sources[0]?.id,
                                        ),
                                      )
                                      .map((proposal) => (
                                        <SpeakerNameSuggestion
                                          key={`${state.session}:${proposal.id}`}
                                          proposal={proposal}
                                          session={state.session}
                                          onRespond={(accept, side) =>
                                            speakerSuggestions.respond(
                                              proposal,
                                              state.session,
                                              accept,
                                              side,
                                            )
                                          }
                                          onSource={(id) => {
                                            document
                                              .getElementById(
                                                `transcript-line-${id}`,
                                              )
                                              ?.focus({
                                                preventScroll: true,
                                              });
                                            document
                                              .getElementById(
                                                `transcript-line-${id}`,
                                              )
                                              ?.scrollIntoView({
                                                block: 'nearest',
                                              });
                                          }}
                                          onEdit={() =>
                                            setEditingSpeaker({
                                              key: turn.id,
                                              speakerId: proposal.speakerId,
                                            })
                                          }
                                        />
                                      ))}
                                  </article>
                                );
                              })}
                              {transcriptPaused && !reading && (
                                <div className="transcript-jump-latest-anchor">
                                  <button
                                    type="button"
                                    className="transcript-jump-latest"
                                    onClick={jumpToLatestTranscript}
                                  >
                                    <ArrowDown size={14} aria-hidden="true" />
                                    <span>Jump to latest</span>
                                    {unreadTranscriptCount > 0 && (
                                      <span className="transcript-jump-latest-count">
                                        {unreadTranscriptCount} new
                                      </span>
                                    )}
                                  </button>
                                </div>
                              )}
                            </Fragment>
                          ) : echoCount > 0 ? null : (
                            <div className="empty-inline">
                              <MessageCircle size={25} />
                              <h2>
                                {live || simulated
                                  ? 'A conversation starts here.'
                                  : 'No transcript yet.'}
                              </h2>
                              <p>
                                {live
                                  ? sourceApp
                                    ? 'Lines from the app appear a few seconds after they’re heard.'
                                    : 'Lines appear a few seconds after they’re spoken.'
                                  : sessionLive
                                    ? 'No lines transcribed.'
                                    : simulated
                                      ? 'Replay lines appear here.'
                                      : 'Lines appear here during a live session.'}
                              </p>
                            </div>
                          )}
                        </>
                      );
                    })()}
                  </div>
                )}
              </section>

              {splitContent && (
                <PanelDivider
                  label="Notes and transcript"
                  controls="meeting-editor"
                  className="content-divider"
                  value={notesWidth}
                  min={260}
                  max={notesMax}
                  onChange={resizeNotes}
                />
              )}
              <aside
                className={`companion${isReady ? ' is-standby' : isEnded ? ' is-ended-standby' : ''}`}
                aria-label="Question companion"
                onKeyDown={dropHeldPresses}
              >
                <div className="companion-heading">
                  <h2>Cues</h2>
                  {isReady && (
                    <span className="companion-state-tag">
                      {liveStatus?.available ? 'Standby' : 'Unavailable'}
                    </span>
                  )}
                  {isEnded && (
                    <span className="companion-state-tag">Stopped</span>
                  )}
                </div>
                {(isReady || isEnded) && !state.cue ? (
                  <p className="companion-ready-note">
                    {isEnded
                      ? 'Cues have stopped.'
                      : liveStatus?.available
                        ? liveStatus.cueProvider
                          ? 'During a session, a cue shows here only when it helps.'
                          : 'During a session, cues appear one at a time when available.'
                        : 'Live cues are unavailable. Check Settings for provider status and live-session setup requirements.'}
                  </p>
                ) : (
                  <div
                    className={`cue-slot${state.questionSize === 'large' ? ' is-large' : ''}`}
                  >
                    <CueCard
                      cue={state.cue}
                      size={state.questionSize}
                      busy={busy}
                      onDismiss={dismiss}
                      onHold={holdCue}
                      empty={
                        <div className="question-idle">
                          <h3>
                            {preparing
                              ? cancelling
                                ? 'Cancelling start.'
                                : 'Starting session…'
                              : finishing
                                ? 'Finishing session…'
                                : live && state.transcription?.stopped
                                  ? 'Transcription stopped.'
                                  : state.cuesPaused
                                    ? 'Cues are paused.'
                                    : cuesOff
                                      ? 'Cues are off.'
                                      : live || simulated
                                        ? 'A little room to think.'
                                        : 'Cues have stopped.'}
                          </h3>
                          <p>
                            {preparing
                              ? cancelling
                                ? 'Waiting for preparation to finish before you can start again.'
                                : 'Cues will appear here once capture starts.'
                              : finishing
                                ? 'Releasing capture and stopping cues.'
                                : live && state.transcription?.stopped
                                  ? 'Check the alert above to restore live cues.'
                                  : state.cuesPaused
                                    ? 'Speech during the pause won’t trigger cues.'
                                    : cuesOff
                                      ? 'New speech won’t trigger cues.'
                                      : live || simulated
                                        ? 'Nothing to answer.'
                                        : 'Start a new session for cues.'}
                          </p>
                        </div>
                      }
                    />
                    {(live || simulated) &&
                      !state.cuesPaused &&
                      !(live && state.transcription?.stopped && !state.cue) && (
                        <p className="companion-footnote">
                          {state.live && capture.state?.processor
                            ? capture.state.approved
                              ? 'Cues come from the model on approved lines.'
                              : 'Cues are off until you enable Cue processing above.'
                            : state.live
                              ? 'Phrase rules only—use a cue or let it pass.'
                              : 'Fictional replay with pre-authored cues.'}
                        </p>
                      )}
                  </div>
                )}
                {state.liveList && (
                  <LiveList
                    list={state.liveList}
                    elapsedMs={state.elapsedMs}
                    onCitation={showCitation}
                  />
                )}
                {isEnded && (
                  <CalendarSeriesOffer
                    meetingId={sessionHistory?.kept?.id}
                    afterStop
                    refreshKey={historyRevision}
                    seriesButton
                    onOpenSeries={(series) =>
                      openSeries(sessionHistory!.kept!.id, series)
                    }
                    onChanged={() => setHistoryRevision((count) => count + 1)}
                  />
                )}
                {isEnded && (
                  <WrapUp
                    meeting={wrapUpMarks.meeting}
                    marks={wrapUpMarks.marks}
                    unticked={unticked.held}
                    checking={unticked.checking}
                    unread={unticked.unread}
                    notice={unticked.notice}
                    onOpenMark={(transcriptLineIndex) => {
                      const { meeting } = wrapUpMarks;
                      if (meeting)
                        openKeptMeeting(meeting.id, {
                          target: {
                            revision: meeting.revision,
                            transcriptLineIndex,
                          },
                        });
                    }}
                    onCarry={(key) => {
                      // The same choice "Bring to next call" makes: Rust
                      // checks the row against its source and stores its
                      // IDs. The row leaves this page once that is done.
                      const { question, commitment } = unticked.find(key);
                      const choice = question
                        ? questionChoice(question)
                        : commitment &&
                          commitmentChoice(
                            commitment.record,
                            commitment.seriesId,
                          );
                      if (!choice) return;
                      nextCall.set(choice, true).then(
                        (written) => {
                          if (written !== 'done') return;
                          // Focus follows the last row to the checklist.
                          if (unticked.take(key)) setLooseEndsFocus({});
                        },
                        (message: string) => unticked.refuse(message),
                      );
                    }}
                  />
                )}
                <SessionLooseEndsChecklist
                  items={nextCall.questions}
                  commitments={nextCall.commitments}
                  checking={!nextCall.ready}
                  focusTarget={looseEndsFocus}
                  onFocusSettled={settleLooseEndsFocus}
                  onToggleCommitment={nextCall.cover}
                  onRemoveCommitment={(key) => {
                    const item = nextCall.commitments.find(
                      (item) => item.key === key,
                    );
                    if (item)
                      nextCall.remove(
                        commitmentChoice(item.record, item.seriesId),
                      );
                  }}
                  unread={nextCall.unread}
                  onOpenCommitmentSource={(looseEnd, record, source) =>
                    openKeptMeeting(record.id.meetingId, {
                      target: { revision: record.meetingRevision, ...source },
                      looseEnd,
                    })
                  }
                  targetLabel={looseEndsTargetLabel}
                  invalidationNotice={nextCall.notice}
                  onToggleChecked={nextCall.cover}
                  onRemoveItem={(key) => {
                    const item = nextCall.questions.find(
                      (item) => item.key === key,
                    );
                    if (item) nextCall.remove(questionChoice(item));
                  }}
                  onClearAll={nextCall.clear}
                  onDismissNotice={nextCall.dismiss}
                />
              </aside>
              <div className="meeting-prep-group">
                <section
                  className="meeting-focus"
                  aria-labelledby="meeting-focus-title"
                  onKeyDown={dropHeldPresses}
                >
                  <details
                    className="focus-disclosure"
                    open={focusExpanded}
                    onToggle={(event) =>
                      setFocusExpanded(event.currentTarget.open)
                    }
                  >
                    <summary id="meeting-focus-title">
                      This meeting{' '}
                      <span>
                        {state.sessionMode === 'interview' && 'Interview · '}

                        {suggesting
                          ? 'Asking Granola…'
                          : suggestions !== null
                            ? 'Suggestions ready'
                            : focus.trim()
                              ? 'Edit focus'
                              : 'Add focus · optional'}
                      </span>
                    </summary>
                    <SessionMode
                      mode={state.sessionMode}
                      locked={live || simulated || preparing || finishing}
                      busy={busy || startPending}
                      prepared={!!preparedCalendarEvent && !sessionLive}
                      inMemory={preparedInMemory(history)}
                      onChange={async (mode) => {
                        if (held())
                          throw new Error(hold || 'Try again in a moment.');
                        await bridge.command('set_session_mode', {
                          mode,
                          text: shownText.current ?? 0,
                        });
                        if (preparedCalendarEventRef.current && !sessionLive) {
                          setPreparedMarkersRevision((n) => n + 1);
                        }
                      }}
                    />
                    <div className="meeting-focus-heading">
                      <div>
                        <p id="meeting-focus-help" className="small muted">
                          {holdNoticed
                            ? hold
                            : isEnded
                              ? 'Up to 5 short topics, word-matched for cues during this session.'
                              : preparedCalendarEvent && !sessionLive
                                ? `Up to 5 short topics you want to cover, word-matched and kept for this meeting ${preparedInMemory(history) ? 'until you quit' : `on ${thisDevice(platform)}`}.`
                                : 'Add up to 5 topics to match cues. Saved meetings and local recovery files can include these topics.'}
                        </p>
                      </div>
                      {focus.trim().length > 0 &&
                        unsaved.focus === undefined && (
                          <button
                            ref={clearButton}
                            type="button"
                            className="text-button"
                            disabled={busy}
                            {...heldButton}
                            onClick={whenFree(clearFocus)}
                          >
                            Clear
                          </button>
                        )}
                    </div>
                    {endedFocus !== null &&
                      endedFocus.length > 0 &&
                      endedFocus === focus.trim() && (
                        <p className="small muted" role="status">
                          Kept from the session that just ended.
                        </p>
                      )}
                    <div className="setting-control">
                      <label htmlFor="meeting-focus">
                        Focus <span className="muted small">· optional</span>
                      </label>
                      <div className="focus-input-row">
                        <textarea
                          id="meeting-focus"
                          ref={focusField}
                          aria-describedby={`${hold ? 'fields-held ' : ''}${unsaved.focus === undefined ? '' : 'focus-unsaved '}meeting-focus-help${
                            focusError ? ' meeting-focus-error' : ''
                          }`}
                          readOnly={!!hold || unsaved.focus !== undefined}
                          value={unsaved.focus?.text ?? focus}
                          rows={3}
                          spellCheck={false}
                          onChange={(e) => {
                            if (held()) return;
                            focusEdit.current++;
                            setFocus(e.target.value);
                          }}
                          onBlur={(e) => {
                            if (skipFocusBlur.current) {
                              skipFocusBlur.current = false;
                              return;
                            }
                            // Submitted when the fields were held.
                            if (held()) return;
                            if (
                              !clearButton.current ||
                              e.relatedTarget !== clearButton.current
                            )
                              saveFocus();
                          }}
                        />
                        <button
                          type="button"
                          className={`dictation-button${focusDictating ? ' is-listening' : ''}`}
                          aria-label={
                            focusDictating ? 'Stop dictating' : 'Dictate focus'
                          }
                          aria-pressed={focusDictating}
                          aria-describedby={
                            focusDictationBlock?.visibleHint
                              ? 'focus-dictation-hint'
                              : undefined
                          }
                          disabled={
                            focusDictating
                              ? dictation.busy
                              : !!focusDictationBlock
                          }
                          title={
                            focusDictating
                              ? 'Stop dictating'
                              : (focusDictationBlock?.reason ?? 'Dictate focus')
                          }
                          {...(focusDictating
                            ? { 'data-stops': 'start' }
                            : { 'data-starts': true })}
                          onMouseDown={() => {
                            if (!focusDictating && !focusDictationBlock) {
                              skipFocusBlur.current = true;
                            }
                          }}
                          {...heldButton}
                          onClick={(event) => {
                            dropSecondPress(event.nativeEvent);
                            skipFocusBlur.current = false;
                            whenFree(() => toggleDictation('focus'))();
                          }}
                        >
                          {focusDictating ? (
                            <Square size={14} aria-hidden="true" />
                          ) : (
                            <Mic size={16} aria-hidden="true" />
                          )}
                        </button>
                      </div>
                      {unsaved.focus !== undefined && (
                        <UnsavedText
                          id="focus-unsaved"
                          field="focus"
                          from={unsaved.focus.from}
                          text={unsaved.focus.text}
                          inSession={sessionLive}
                          onShowCurrent={() => showCurrent('focus')}
                        />
                      )}
                      {focusDictationFeedback && (
                        <p
                          className={
                            focusDictationFeedback.kind === 'error'
                              ? 'dictation-error'
                              : 'dictation-status'
                          }
                          role={
                            focusDictationFeedback.kind === 'error'
                              ? 'alert'
                              : 'status'
                          }
                        >
                          {focusDictationFeedback.kind === 'status' &&
                            focusDictating && (
                              <span
                                className="dictation-dot"
                                aria-hidden="true"
                              />
                            )}
                          {focusDictationFeedback.text}
                        </p>
                      )}
                      {!focusDictationFeedback &&
                        focusDictationBlock?.visibleHint && (
                          <p
                            id="focus-dictation-hint"
                            className="small muted dictation-hint"
                          >
                            {focusDictationBlock.reason}
                          </p>
                        )}
                      {focusError && (
                        <p id="meeting-focus-error" role="alert">
                          Focus wasn't applied. {focusError} Edit the lines and
                          leave the field to try again, or Clear.
                        </p>
                      )}
                      {canSuggest &&
                        suggestions === null &&
                        unsaved.focus === undefined && (
                          <div className="suggest-focus">
                            <button
                              type="button"
                              className="secondary-button"
                              ref={suggestionButton}
                              disabled={busy}
                              // Keep keyboard focus while waiting; the handler guards repeats.
                              aria-disabled={suggesting || undefined}
                              onClick={() => void suggestFocus()}
                            >
                              {suggesting
                                ? 'Asking Granola…'
                                : 'Suggest from Granola'}
                            </button>
                            {suggesting && (
                              <p className="small muted" role="status">
                                Waiting for suggestions. You can keep working or
                                disconnect in Prior context.
                              </p>
                            )}
                            {suggestionError && (
                              <p role="alert">
                                {suggestionError} Ask again, or type your own
                                focus.
                              </p>
                            )}
                            <p className="small muted">
                              Asks Granola’s assistant once about your last 30
                              days of notes. Nothing else leaves{' '}
                              {thisDevice(platform)}.
                            </p>
                          </div>
                        )}
                      {suggestions !== null && (
                        <fieldset
                          className="suggest-focus"
                          ref={suggestionList}
                          tabIndex={-1}
                        >
                          <legend>
                            Granola suggests
                            {roomForSuggestions < suggestions.length && (
                              <span className="muted small">
                                {' '}
                                · room for {roomForSuggestions} more{' '}
                                {roomForSuggestions === 1 ? 'line' : 'lines'}
                              </span>
                            )}
                          </legend>
                          {suggestions.length === 0 && (
                            <p className="small muted">
                              Nothing came back. Type what matters instead.
                            </p>
                          )}
                          {suggestions.map((line) => (
                            <label key={line} className="suggest-line">
                              <input
                                type="checkbox"
                                checked={ticked.includes(line)}
                                disabled={
                                  !ticked.includes(line) &&
                                  ticked.length >= roomForSuggestions
                                }
                                onChange={(e) =>
                                  setTicked((current) =>
                                    e.target.checked
                                      ? [...current, line]
                                      : current.filter((seen) => seen !== line),
                                  )
                                }
                              />
                              <span>{line}</span>
                            </label>
                          ))}
                          <div className="dialog-actions">
                            <button
                              type="button"
                              className="secondary-button"
                              disabled={busy}
                              onClick={closeSuggestions}
                            >
                              Dismiss
                            </button>
                            <button
                              type="button"
                              className="primary-button"
                              disabled={busy || ticked.length === 0}
                              {...heldButton}
                              onClick={whenFree(acceptSuggestions)}
                            >
                              Add {ticked.length || ''} to the focus
                            </button>
                          </div>
                          <p className="small muted">
                            Suggestions come from Granola; only ticked lines are
                            added.
                          </p>
                        </fieldset>
                      )}
                    </div>
                  </details>
                </section>
                <ContextNotes
                  items={contextItems}
                  busy={busy}
                  onNotice={setNotice}
                  onGranola={granolaChanged}
                  onOpenMeetings={openSavedMeetings}
                  onOpenImportedContext={openImportedContext}
                  onOpenSettings={() => openSettingsSection('meetings')}
                />
              </div>
            </div>
            <footer className="notebook-footer">
              <ShieldCheck size={15} />
              <p>
                {live || preparing || finishing
                  ? (unsavedFooter(history, 'live') ??
                    'In memory while running; non-empty live sessions save to Meetings on stop unless changed in Settings.')
                  : sessionLive
                    ? sessionHistory?.kept
                      ? 'Saved meetings stay on this computer until you delete them. Exports and backups have their own lifecycle.'
                      : sessionHistory?.copyWaits
                        ? `An unencrypted recovery copy stays on ${thisDevice(platform)} until you save or discard it. It doesn’t include later changes.`
                        : (unsavedFooter(history, 'ended') ??
                          'In memory until you quit or start another session, unless you save or export it.')
                    : preparedCalendarEvent
                      ? preparedInMemory(history)
                        ? 'Notes, focus, and session type for this meeting stay until you quit.'
                        : history === 'newer'
                          ? `Notes, focus, and session type for this meeting stay on ${thisDevice(platform)} for 30 days after it. Meetings aren’t saved on Stop.`
                          : `Notes, focus, and session type for this meeting stay on ${thisDevice(platform)} until its session is saved to Meetings, or for 30 days after it.`
                      : (unsavedFooter(history, 'ready') ??
                        'Notes stay until you quit. Meetings save locally on Stop; change this in Settings.')}
              </p>
            </footer>
          </div>
        )}

        {view === 'meetings' && (
          <div className="secondary-page history-page">
            <nav className="ci-subtabs" aria-label="Meetings views">
              <button
                type="button"
                className={`ci-subtab${meetingsTab === 'saved' ? ' is-active' : ''}`}
                aria-current={meetingsTab === 'saved' ? 'page' : undefined}
                onClick={() => setMeetingsTab('saved')}
              >
                Saved meetings
              </button>
              <button
                type="button"
                className={`ci-subtab${meetingsTab === 'imported' ? ' is-active' : ''}`}
                aria-current={meetingsTab === 'imported' ? 'page' : undefined}
                onClick={() => setMeetingsTab('imported')}
              >
                Imported context
              </button>
            </nav>
            <hr className="ci-rule" />
            {openMeetingRequest?.looseEnd && (
              <div className="loose-ends-return">
                <button
                  type="button"
                  className="secondary-button"
                  onClick={() => openLooseEnds(openMeetingRequest.looseEnd)}
                >
                  <ArrowLeft size={16} aria-hidden="true" />
                  {live ? 'Back to call' : 'Back to notebook'}
                </button>
              </div>
            )}
            {meetingsTab === 'saved' ? (
              <MeetingHistory
                refreshKey={historyRevision}
                followUpWarningId={followUp.draft.dirty ? sourceId : undefined}
                onDeleted={(id) => {
                  if (id === sourceId) removeFollowUp();
                  setUnsavedTexts((shown) =>
                    shown.filter(({ meeting }) => meeting !== id),
                  );
                  nextCall.reread();
                }}
                onChangedAfterLeaving={() =>
                  setHistoryRevision((count) => count + 1)
                }
                openRequest={openMeetingRequest}
                tray={lineTray}
                deletionWaits={deletionWaits}
                onSeriesDissolved={nextCall.reread}
                onSeriesInvalidated={nextCall.reread}
                callChoice={{
                  live: looseEndsTargetLabel === 'this live session',
                  chosen: nextCall.chosen,
                  count: nextCall.count,
                  busy: nextCall.busy,
                  under: (seriesId, meetingId) =>
                    nextCall.questions.filter(
                      (item) =>
                        item.seriesId === seriesId &&
                        (!meetingId || item.citation.meetingId === meetingId),
                    ).length +
                    nextCall.commitments.filter(
                      (item) =>
                        item.seriesId === seriesId &&
                        (!meetingId || item.record.id.meetingId === meetingId),
                    ).length,
                  set: nextCall.set,
                  onOpen: () => openLooseEnds(),
                }}
              />
            ) : (
              <ImportedContextView
                onOpenIntegrations={() => openSettingsSection('integrations')}
              />
            )}
          </div>
        )}

        {view === 'settings' && (
          <div
            ref={keepFocus}
            className="secondary-page settings-page"
            onKeyDown={dropHeldPresses}
          >
            <div className="settings-page-head">
              <h1>Settings</h1>
              <nav className="settings-nav" aria-label="Settings sections">
                {(
                  [
                    ['providers', 'Providers & keys'],
                    ['cues', 'Cues & companion'],
                    ['capture', 'Capture & prompts'],
                    ['meetings', 'Meetings & storage'],
                    ['integrations', 'Integrations'],
                    ['privacy', 'Privacy & setup'],
                  ] as const
                ).map(([sectionId, label]) => (
                  <a
                    key={sectionId}
                    data-label={label}
                    href={`#settings-${sectionId}`}
                    className={
                      settingsSection === sectionId ? 'is-active' : undefined
                    }
                    aria-current={
                      settingsSection === sectionId ? 'page' : undefined
                    }
                    onClick={(event) => {
                      event.preventDefault();
                      setSettingsSection(sectionId);
                    }}
                  >
                    {label}
                  </a>
                ))}
              </nav>
            </div>

            <div
              className="settings-group"
              id="settings-providers"
              hidden={settingsSection !== 'providers'}
            >
              <div className="settings-group-head">
                <h2
                  id="settings-group-providers"
                  className="settings-group-heading"
                >
                  Providers &amp; keys
                </h2>
              </div>
              <ProviderKeys
                key={settingsEpoch}
                onPreferencesChange={(nextStt) => {
                  if (nextStt) setSttProvider(nextStt);
                  refreshLiveStatus();
                }}
                onKeysChanged={(nextKeys) => {
                  if (nextKeys) {
                    setKeysAvailable(true);
                    setInitialKeys(nextKeys);
                  }
                  refreshLiveStatus();
                }}
              />
              <PermissionCheck key={`permissions-${settingsEpoch}`} />
              <section className="setting">
                <div>
                  <h3
                    className="setting-heading"
                    id="live-transcription"
                    tabIndex={-1}
                  >
                    Live transcription
                  </h3>
                  <p className="small muted" role="status">
                    {liveTranscriptionStatusText(
                      bridge.desktop,
                      liveStatus,
                      sttProvider,
                      keysAvailable ? initialKeys : null,
                    )}
                  </p>
                  <details className="settings-more">
                    <summary>Details</summary>
                    <p>
                      TalkQTE does not transcribe on this device. Pressing Start
                      live session sends audio (from your mic and, on macOS
                      14.2+ and Windows 10 version 2004+, system audio) to{' '}
                      {liveStatus?.transcription ??
                        'your transcription service'}{' '}
                      and recent lines to{' '}
                      {liveStatus?.cueProvider ?? 'your cue service'} with your
                      keys. Audio is sent until you stop; lines are not sent
                      while cues are paused or off.{' '}
                      {state?.recordAudio
                        ? audioRefused
                          ? 'Local audio recording is on, but nothing is recorded while meetings can’t be saved.'
                          : `Local audio recording is on, so each session’s audio is also kept on ${thisDevice(platform)}.`
                        : 'Audio is not written to disk unless local audio recording is on (off by default).'}
                    </p>
                  </details>
                </div>
              </section>
            </div>

            <div
              className="settings-group"
              id="settings-cues"
              hidden={settingsSection !== 'cues'}
            >
              <div className="settings-group-head">
                <h2 id="settings-group-cues" className="settings-group-heading">
                  Cues &amp; companion
                </h2>
              </div>
              <section className="setting">
                <div>
                  <h3 className="setting-heading">Your name</h3>
                  <p id="user-name-help">
                    Highlights questions asked of you by name as Asked you so
                    they stay while you answer. Saved on {thisDevice(platform)}.
                  </p>
                </div>
                <div className="setting-control">
                  <label htmlFor="user-name">Name</label>
                  <input
                    id="user-name"
                    aria-describedby={
                      nameError
                        ? 'user-name-help user-name-error'
                        : 'user-name-help'
                    }
                    type="text"
                    value={userName}
                    maxLength={40}
                    autoComplete="off"
                    spellCheck={false}
                    onChange={(e) => {
                      nameEdit.current++;
                      setUserName(e.target.value);
                    }}
                    onBlur={saveName}
                    onKeyDown={(e) => {
                      // Enter that confirms an input-method composition is not
                      // a submission. Safari reports it as keyCode 229 after
                      // compositionend.
                      if (
                        e.key === 'Enter' &&
                        !e.nativeEvent.isComposing &&
                        e.keyCode !== 229
                      )
                        saveName();
                    }}
                  />
                  {nameError && (
                    <p
                      id="user-name-error"
                      className="setting-error"
                      role="alert"
                    >
                      Name wasn't changed. {nameError} Edit the name to try
                      again.
                    </p>
                  )}
                </div>
              </section>
              <section className="setting" aria-labelledby="mention-cues-title">
                <div>
                  <div className="setting-header">
                    <h3 className="setting-heading" id="mention-cues-title">
                      <label htmlFor="mention-cues">Mentioned you</label>
                    </h3>
                    <label className="switch-target">
                      <input
                        id="mention-cues"
                        type="checkbox"
                        role="switch"
                        aria-labelledby="mention-cues-title"
                        aria-describedby="mention-cues-help"
                        checked={state.mentionCues === true}
                        disabled={busy}
                        onChange={(e) =>
                          void run(() =>
                            bridge.command('set_mention_cues', {
                              enabled: e.target.checked,
                            }),
                          )
                        }
                      />
                    </label>
                  </div>
                  <p id="mention-cues-help">
                    Experimental: shows a line said to you by name, at most
                    every 3 minutes.{' '}
                    {state.userName
                      ? 'Uses your name above.'
                      : 'Add your name above to use it.'}
                  </p>
                </div>
              </section>
              {/* Hidden while the engine has the time check off
                  (TIME_CHECK_ENABLED, docs/agenda-time-check.md). */}
              {state.timeCheckAvailable === true && (
                <section className="setting" aria-labelledby="time-check-title">
                  <div>
                    <div className="setting-header">
                      <h3 className="setting-heading" id="time-check-title">
                        <label htmlFor="time-check">
                          Time check near the end of calendar meetings
                        </label>
                      </h3>
                      <label className="switch-target">
                        <input
                          id="time-check"
                          type="checkbox"
                          role="switch"
                          aria-labelledby="time-check-title"
                          aria-describedby="time-check-help"
                          checked={state.timeCheck !== false}
                          disabled={busy}
                          onChange={(e) =>
                            void run(() =>
                              bridge.command('set_time_check', {
                                enabled: e.target.checked,
                              }),
                            )
                          }
                        />
                      </label>
                    </div>
                    <p id="time-check-help">
                      Once per meeting, shows the time left when some focus
                      lines have not been raised yet. Decided on this Mac;
                      nothing is sent.
                    </p>
                  </div>
                </section>
              )}
              <section className="setting">
                <div>
                  <h3 className="setting-heading">Cue text size</h3>
                  <p
                    className={`appearance-example question-${state.questionSize}`}
                  >
                    Who will take the first draft?
                  </p>
                </div>
                <div className="setting-control">
                  <label htmlFor="question-size">Size</label>
                  <select
                    id="question-size"
                    value={state.questionSize}
                    disabled={busy}
                    onChange={(e) =>
                      void run(() =>
                        bridge.command('set_question_size', {
                          value: e.target.value as Snapshot['questionSize'],
                        }),
                      )
                    }
                  >
                    <option value="standard">Standard</option>
                    <option value="large">Larger</option>
                  </select>
                </div>
              </section>
              <section className="setting">
                <div>
                  <h3 className="setting-heading">Cue timing</h3>
                  <p>
                    Balanced waits 10s between cues; Quiet waits 30s. Focused
                    shows only cues matching your Focus lines, your name, or
                    prior notes.
                  </p>
                </div>
                <label className="visually-hidden" htmlFor="sensitivity">
                  Cue timing
                </label>
                <select
                  id="sensitivity"
                  value={state.sensitivity}
                  onChange={(e) =>
                    void run(() =>
                      bridge.command('set_sensitivity', {
                        value: e.target.value as Snapshot['sensitivity'],
                      }),
                    )
                  }
                >
                  <option value="balanced">Balanced</option>
                  <option value="focused">Focused · only what matters</option>
                  <option value="quiet">Quiet</option>
                </select>
              </section>
              <CueRequestSettings
                key={`cue-requests-${settingsEpoch}`}
                onPreferencesChange={refreshLiveStatus}
              />
              <section className="setting">
                <div>
                  <div className="setting-header">
                    <h3 className="setting-heading">
                      <label htmlFor="show-companion">Show the companion</label>
                    </h3>
                    <label className="switch-target">
                      <input
                        id="show-companion"
                        type="checkbox"
                        role="switch"
                        checked={state.overlayEnabled}
                        disabled={!bridge.desktop || busy}
                        onChange={(e) =>
                          void run(() =>
                            bridge.command('set_overlay', {
                              enabled: e.target.checked,
                            }),
                          )
                        }
                      />
                    </label>
                  </div>
                  <p>
                    {bridge.desktop
                      ? 'Hiding it doesn’t stop the mic. May appear when sharing your screen.'
                      : 'Available in the desktop app. The browser preview shows cues inside the notebook.'}
                  </p>
                </div>
              </section>
              <section className="setting">
                <div>
                  <h3 className="setting-heading">Companion position</h3>
                  <p>
                    Drag the companion to move it; TalkQTE remembers where you
                    put it.
                    {!bridge.desktop && ' Applies in the desktop app.'}
                  </p>
                </div>
                <div className="setting-control">
                  <label htmlFor="companion-position">Position</label>
                  <select
                    id="companion-position"
                    value={state.companionPosition}
                    disabled={busy}
                    onChange={(e) =>
                      void run(() =>
                        bridge.command('set_companion_position', {
                          value: e.target
                            .value as Snapshot['companionPosition'],
                        }),
                      )
                    }
                  >
                    <option value="bottomRight">Bottom right</option>
                    <option value="topCenter">Top center · near camera</option>
                    <option value="topLeft">Top left</option>
                    <option value="topRight">Top right</option>
                  </select>
                  {bridge.desktop && (
                    <button
                      type="button"
                      className="secondary-button"
                      disabled={busy}
                      onClick={() =>
                        void run(() =>
                          bridge.command('set_companion_position', {
                            value: state.companionPosition,
                          }),
                        )
                      }
                    >
                      Move back here
                    </button>
                  )}
                </div>
              </section>
            </div>

            <div
              className="settings-group"
              id="settings-capture"
              hidden={settingsSection !== 'capture'}
            >
              <div className="settings-group-head">
                <h2
                  id="settings-group-capture"
                  className="settings-group-heading"
                >
                  Capture &amp; prompts
                </h2>
              </div>

              <div
                className="settings-subgroup"
                role="group"
                aria-labelledby="settings-device-checks"
              >
                <h3
                  id="settings-device-checks"
                  className="settings-subgroup-label"
                >
                  Local device checks
                </h3>
                <div className="settings-device-stack">
                  {!liveCaptureBar && (
                    <MicrophoneControl
                      microphone={microphone}
                      inSettings
                      sourceMayBeCapturing={
                        !!capture.state?.source?.mayBeCapturing
                      }
                    />
                  )}
                  <CameraCheck
                    visible={
                      view === 'settings' && settingsSection === 'capture'
                    }
                  />
                </div>
              </div>

              <section className="setting" aria-labelledby="record-audio-title">
                <div>
                  <div className="setting-header">
                    <h3 className="setting-heading" id="record-audio-title">
                      <label htmlFor="record-audio">
                        Keep a local audio recording of each session
                      </label>
                    </h3>
                    <label className="switch-target">
                      <input
                        id="record-audio"
                        type="checkbox"
                        role="switch"
                        aria-labelledby="record-audio-title"
                        aria-describedby="record-audio-help"
                        checked={state.recordAudio === true}
                        disabled={
                          busy || (!!platform && platform.os !== 'macos')
                        }
                        onChange={(e) =>
                          void run(() =>
                            bridge.command('set_record_audio', {
                              enabled: e.target.checked,
                            }),
                          )
                        }
                      />
                    </label>
                  </div>
                  <p id="record-audio-help">
                    Off unless you turn it on. Each session&apos;s microphone
                    and call audio is kept with its meeting, only on{' '}
                    {thisDevice(platform)}, never uploaded by TalkQTE, and
                    deleted with the meeting. The other people on the call are
                    recorded too: recording other people can require their
                    consent, and telling them is your responsibility. Applies
                    from the next session.
                    {platform &&
                      platform.os !== 'macos' &&
                      ' Available in the macOS app only.'}
                  </p>
                </div>
              </section>

              <ScreenReadingSetting
                key={`screen-reading-${settingsEpoch}`}
                reading={screenReading}
                cueProvider={liveStatus?.cueProvider}
                live={live}
              />

              <MeetNamesCheck key={`meet-names-${settingsEpoch}`} />

              <CallPromptSetting
                key={settingsEpoch}
                transcription={liveStatus?.transcription}
                cueProvider={liveStatus?.cueProvider}
              />

              <MenuBarSettings key={`menu-bar-${settingsEpoch}`} />

              <h3
                id="settings-calendars"
                className="settings-subgroup-label"
                tabIndex={-1}
              >
                Calendars
              </h3>
              <CalendarSettings
                key={`calendar-${settingsEpoch}`}
                agendaSnapshot={calendarSnap}
                onAgendaChange={applyCalendarSnapshot}
                directStatus={directCalendarStatus}
                directBackendRegistered={directBackendRegistered}
                directBusyAccountIds={directBusyAccountIds}
                directActionError={directActionError}
                nowEpochS={nowEpochS}
                directConnectFailure={directConnectFailure}
                onConnectDirect={handleConnectDirectCalendar}
                onCancelDirectConnect={handleCancelDirectConnect}
                onSelectDirectCalendars={handleSelectDirectCalendars}
                onSyncDirectAccount={handleSyncDirectAccount}
                onDisconnectDirectAccount={handleDisconnectDirectAccount}
              />
            </div>

            <div
              className="settings-group"
              id="settings-meetings"
              hidden={settingsSection !== 'meetings'}
            >
              <div className="settings-group-head">
                <h2
                  id="settings-group-meetings"
                  className="settings-group-heading"
                >
                  Meetings &amp; storage
                </h2>
              </div>
              <MeetingHistorySettings
                key={`history-${settingsEpoch}`}
                warnFollowUp={!!sourceId && followUp.draft.dirty}
                onDeleted={() => {
                  if (sourceId) removeFollowUp();
                  setUnsavedTexts([]);
                  setHistoryRevision((r) => r + 1);
                }}
                deletionWaits={deletionWaits}
              />
              <MeetingsForAiAppsSetting
                key={`ai-apps-${settingsEpoch}`}
                reread={`${historyRevision}:${view === 'settings' && settingsSection === 'meetings'}`}
                onOpenMeetings={openSavedMeetings}
              />
            </div>

            <div
              className="settings-group"
              id="settings-integrations"
              hidden={settingsSection !== 'integrations'}
            >
              <div className="settings-group-head">
                <h2
                  id="settings-group-integrations"
                  className="settings-group-heading"
                >
                  Integrations
                </h2>
              </div>
              <IntegrationsSettingsSection
                key={`integrations-${settingsEpoch}`}
                onOpenImportedContext={openImportedContext}
              />
            </div>

            <div
              className="settings-group"
              id="settings-privacy"
              hidden={settingsSection !== 'privacy'}
            >
              <div className="settings-group-head">
                <h2
                  id="settings-group-privacy"
                  className="settings-group-heading"
                >
                  Privacy &amp; setup
                </h2>
              </div>
              <section className="setting">
                <div>
                  <h3 className="setting-heading">Your data</h3>
                  <p>
                    During a live session, audio and recent lines go only to
                    your providers.
                  </p>
                  <details className="settings-more">
                    <summary>Details</summary>
                    <p>
                      Ask, meeting notes and dictation also send to those
                      providers, only when you use them. Microphone check and
                      camera check record and send nothing. Transcripts and
                      notes are saved on {thisDevice(platform)} as Meetings
                      &amp; storage says, with an unencrypted recovery copy
                      during a session unless Don’t save is chosen. Audio is
                      kept there only when local audio recording is on. Text
                      read from the meeting window, if you turn that on, is
                      saved with its meeting and sent only with a question in
                      Ask. Exports contain only the text you review.
                    </p>
                  </details>
                </div>
                <ShieldCheck size={24} />
              </section>
              {keysAvailable && (
                <section className="setting">
                  <div>
                    <h3 className="setting-heading">Setup walkthrough</h3>
                  </div>
                  <button
                    type="button"
                    className="secondary-button"
                    onClick={(event) => {
                      dropSecondPress(event.nativeEvent);
                      reopenOnboarding();
                    }}
                  >
                    Set up TalkQTE again
                  </button>
                </section>
              )}
              <section className="setting">
                <div>
                  <h3
                    ref={panelSizesHeading}
                    className="setting-heading"
                    tabIndex={-1}
                  >
                    Panel sizes
                  </h3>
                </div>
                <button
                  type="button"
                  className="secondary-button"
                  disabled={
                    preferredListWidth === null &&
                    notesRatio === defaultNotesRatio
                  }
                  onClick={() => {
                    setPreferredListWidth(null);
                    setNotesRatio(defaultNotesRatio);
                    setNotice('Panel sizes reset.');
                    // The pressed button is disabled from here on.
                    panelSizesHeading.current?.focus();
                  }}
                >
                  Reset panel sizes
                </button>
              </section>
              <SavedSettings
                onReset={() => {
                  setPreferredListWidth(null);
                  setNotesRatio(defaultNotesRatio);
                  setUserName('');
                  confirmedName.current = '';
                  setNameError('');
                  closePreparedCalendar.current(forgetAgendaTitle);
                  setScheduleGlanceOpen(false);
                  setSettingsEpoch((epoch) => epoch + 1);
                }}
              />
              <UpdateSettings
                key={`updates-${settingsEpoch}`}
                initialStatus={updateStatus}
              />
              <Diagnostics
                current={() => ({
                  desktop: bridge.desktop,
                  session: state,
                  processing: capture.state ?? null,
                  microphone: microphone.state,
                  liveAvailable: liveStatus?.available ?? null,
                })}
              />
            </div>
          </div>
        )}
        <div className="visually-hidden" role="status">
          {notice}
        </div>
        <p id="fields-held" className="visually-hidden">
          {hold}
        </p>
        <div className="visually-hidden" role="status" aria-label="Cue">
          {cueNotice}
        </div>
        <p className="visually-hidden" id="panel-resize-help">
          Drag to resize. Left and right arrows adjust width; Home and End use
          the limits. Escape cancels a drag.
        </p>
      </main>
      <dialog
        ref={modal}
        className="export-dialog"
        onCancel={() => setPreview(null)}
        aria-labelledby="export-title"
      >
        <div className="dialog-heading">
          <h2 id="export-title">Review your export</h2>
          <button
            className="icon-button"
            aria-label="Close export preview"
            onClick={(event) => {
              // The page is under the pointer now, with its own buttons.
              dropSecondPress(event.nativeEvent);
              setPreview(null);
            }}
          >
            <X size={20} />
          </button>
        </div>
        <p>The exact text that will be saved as Markdown.</p>
        {preview !== null && (
          <KeepMeetingChoice
            snapshot={state}
            onPreview={setPreview}
            onBusyChange={setExportUpdating}
          />
        )}
        <pre ref={exportPre} tabIndex={-1}>
          {preview}
        </pre>
        {error && (
          <p role="alert" className="export-error">
            {error}
          </p>
        )}
        <p role="status" aria-live="polite" className="export-copy-status">
          {exportCopyStatus}
        </p>
        <div className="dialog-actions">
          <button
            type="button"
            className="secondary-button"
            onClick={(event) => {
              dropSecondPress(event.nativeEvent);
              setPreview(null);
            }}
          >
            Cancel
          </button>
          <button
            type="button"
            className="secondary-button"
            disabled={busy || exportUpdating || !preview?.trim()}
            onClick={() => void copyExport()}
          >
            <Copy size={16} aria-hidden="true" />
            Copy Markdown
          </button>
          <button
            type="button"
            className="primary-button"
            disabled={busy}
            onClick={() =>
              void run(async () => {
                if (await bridge.exportMarkdown()) {
                  setPreview(null);
                  setNotice('Export saved.');
                }
              })
            }
          >
            <ArrowDownToLine size={16} />
            {bridge.desktop ? 'Choose destination' : 'Download Markdown'}
          </button>
        </div>
      </dialog>
    </div>
  );
}

export default function App() {
  return floating ? <FloatingQuestion /> : <Notebook />;
}
