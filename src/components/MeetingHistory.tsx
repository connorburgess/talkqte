import { CalendarSeriesOffer } from './CalendarSeriesOffer';
import {
  Fragment,
  useEffect,
  useId,
  useLayoutEffect,
  useMemo,
  useRef,
  useState,
} from 'react';
import {
  ArrowDownToLine,
  ArrowDown,
  ArrowUp,
  GripVertical,
  ArrowLeft,
  ArrowUpRight,
  ChevronRight,
  Copy,
  Link2,
  ListChecks,
  Pencil,
  Plus,
  Search,
  SlidersHorizontal,
  Trash2,
  X,
} from 'lucide-react';
import { desktop } from '../lib/bridge';
import {
  createMeetingFolder,
  DELETE_WHILE_LIVE,
  deleteKeptMeeting,
  deleteMeetingFolder,
  exportKeptMeeting,
  failure,
  gapText,
  keptMeetingAudioParts,
  keptMeetingMissingAudio,
  unplayedAudioTexts,
  type UnplayedAudio,
  type AudioPart,
  historyStatus,
  keptMeetingExportPreview,
  keptMeetings,
  listMeetingSeries,
  meetingDate,
  minutes,
  openKeptMeeting,
  keptScreenPicture,
  removeKeptScreens,
  positionKeptMeeting,
  renameKeptMeeting,
  renameKeptMeetingSpeaker,
  mergeKeptMeetingSpeaker,
  unmergeKeptMeetingSpeaker,
  renameMeetingFolder,
  setKeptLineMark,
  setKeptMeetingFolder,
  setKeptMeetingArchived,
  sourceNames,
  questionsAskedText,
  type AfterSessionKeep,
  type KeptListing,
  type KeptMeeting,
  type KeptSummary,
  type MeetingSeries,
  type SearchHit,
} from '../lib/meetingHistory';
import { MeetingSearchHits, searchHitKey } from './MeetingSearchHits';
import { MeetingSeriesPicker } from './MeetingSeriesPicker';
import { MeetingSeriesView, type NoteJumpTarget } from './MeetingSeriesView';
import { MeetingCommitmentsPanel } from './MeetingCommitmentsPanel';
import {
  CommitmentsView,
  type CallChoice,
  type CommitmentJumpTarget,
} from './CommitmentsView';
import { clockTime } from '../lib/types';
import { keptMicrophoneLabel } from '../lib/microphone';
import {
  MeetingAudioPlayer,
  type AudioPlaybackState,
  type AudioSeekRequest,
} from './MeetingAudioPlayer';
import { SavedMarks } from './SavedMarks';
import { ScreenDialog, ScreenStrip, ScreenThumb } from './ScreenPictures';
import { SharedScreens } from './SharedScreens';
import { SavedMeetingNotes } from './SavedMeetingNotes';
import { SavedNotesRegeneration } from './SavedNotesRegeneration';
import { SavedMeetingAsk } from './SavedMeetingAsk';
import { SelectedLinesAsk, type Leaving } from './SelectedLinesAsk';
import { pictured, placeScreens, ScreenPictures } from '../lib/screenPictures';
import {
  SETTLE_MS,
  dropHeldPresses,
  dropSecondPress,
  focusQuietly,
  settle,
} from '../lib/secondPress';
import {
  AI_APPS_CAN_READ,
  AI_APPS_MARK,
  setKeptMeetingSharedWithAiApps,
  useMeetingsForAiApps,
} from '../lib/meetingsForAiApps';
import {
  lineNow,
  TRAY_LIMIT,
  trayHit,
  type LineTrayState,
  type TrayLine,
} from '../lib/lineTray';
import { LineTray, trayRowKey } from './LineTray';
import {
  focusLine,
  readPlace,
  restorePlace,
  type TranscriptPlace,
} from '../lib/transcriptPlace';
import {
  ExportItemPicker,
  buildKeptExportLines,
  defaultExportPickerState,
  toExportSelection,
  type ExportPickerState,
} from './ExportItemPicker';
import { SessionCueOutcomes } from './SessionCueOutcomes';
import { NameSpeakers } from './NameSpeakers';
import { SpeakerChip } from './SpeakerChip';
import { speakerQuickLabels } from '../lib/speakerQuickLabels';
import {
  lineSpeaker,
  mergedSpeaker,
  speakerLabel,
  speakerMergeOptions,
} from '../lib/speakerMerges';
import {
  formatTurnTime,
  groupTranscriptTurns,
  turnReplay,
  audioCoversMs,
  availableAudioEndMs,
  type GroupableLine,
} from '../lib/transcriptTurns';
import {
  interleaveTranscriptCues,
  partitionCuesByGaps,
} from '../lib/transcriptCues';
import {
  collectSpeakerOptions,
  filterTranscriptTurns,
  formatTranscriptFilterStatus,
  splitHighlightMatches,
} from '../lib/transcriptSearch';
import { TranscriptInlineCue } from './TranscriptInlineCue';
import './meeting-history.css';
import { copyMarkdownToClipboard } from '../lib/copyMarkdown';
import { useTouchScreen } from '../lib/touchScreen';
import { thisDevice, usePlatform } from '../lib/platform';

function sourceDescription(meeting: KeptMeeting) {
  if (meeting.sources === 'both' && meeting.application) {
    return `Microphone and ${meeting.application}`;
  }
  if (meeting.sources === 'application' && meeting.application) {
    return `Application (${meeting.application})`;
  }
  return sourceNames[meeting.sources];
}

/** The element of an opened meeting that shows the line a search found. */
function searchLineElement(meeting: KeptMeeting, hit: SearchHit) {
  const { line } = hit;
  const summary = '.saved-meeting-notes:not(.saved-notes-regeneration)';
  switch (hit.place) {
    case 'transcript':
    case 'speaker':
      return line === undefined
        ? document.getElementById('saved-meeting-title')
        : document.getElementById(
            `saved-transcript-${meeting.id}-${meeting.revision}-saved-line-${line}`,
          );
    case 'meetingNotes':
      return (
        document.querySelector<HTMLElement>(
          `${summary} [data-note-line="${(line ?? 0) + 1}"]`,
        ) ??
        // A first heading that repeats the section's own is shown once, there.
        document.querySelector<HTMLElement>(`${summary} h2`)
      );
    case 'notes':
      return document.getElementById('saved-own-note-line');
    case 'cue':
      return document.getElementById(`saved-cue-${line}`);
    case 'folder':
      return document.getElementById('saved-meeting-folder');
    case 'title':
      return document.getElementById('saved-meeting-title');
  }
}

const TRAY_FULL = `The tray holds ${TRAY_LIMIT} lines, the most it can. Take one off to add this one.`;
/** A key pressed again this soon after the same control was not meant. */
const KEYS_QUIET_MS = 500;
/** The hint on a meeting's handle, and on a touch screen, where nothing is
 * dragged, the hint on its Move buttons as a group. */
const ORGANIZE_WITH_MOUSE =
  'Drag to a folder or before another meeting. Or use Move up, Move down and Folder.';
const ORGANIZE_BY_TOUCH =
  'Use Move up, Move down and the Folder menu to move this meeting.';

const NO_AUDIO: UnplayedAudio = { lost: [], waiting: [] };

/** Meetings page: saved organization order, search by title or text,
 * open read-only with notes/meeting notes/cues/transcript, rename, export,
 * and delete. */
export function MeetingHistory({
  refreshKey,
  followUpWarningId,
  onDeleted,
  onChangedAfterLeaving,
  openRequest,
  deletionWaits = false,
  onSeriesDissolved,
  onSeriesInvalidated,
  callChoice,
  tray,
}: {
  refreshKey?: number;
  followUpWarningId?: string;
  onDeleted?: (id: string) => void;
  /** A change finished after this page was left. A page opened since may have
   * read the list before the change, and Rust does not announce every one. */
  onChangedAfterLeaving?: () => void;
  openRequest?: {
    id: string;
    seq: number;
    target?: {
      revision: number;
      lineNumber?: number;
      transcriptLineIndex?: number;
    };
    /** Opens this series' Since last time instead of the meeting. */
    series?: string;
  } | null;
  /** A live session is open, so Delete meeting waits for Stop. */
  deletionWaits?: boolean;
  onSeriesDissolved?: (seriesId: string) => void;
  onSeriesInvalidated?: (seriesId: string, message: string) => void;
  callChoice?: CallChoice;
  /** Held above this page, so that it is still there on the next visit. */
  tray: LineTrayState;
}) {
  const id = useId();
  const platform = usePlatform();
  const [query, setQuery] = useState('');
  // Whether AI apps may read shared meetings at all. While that is off, a
  // kept meeting shows nothing about it.
  const aiApps = useMeetingsForAiApps(refreshKey);
  const [showArchived, setShowArchived] = useState(false);
  const [notesOnly, setNotesOnly] = useState(false);
  const [fromDate, setFromDate] = useState('');
  const [toDate, setToDate] = useState('');
  const [filtersOpen, setFiltersOpen] = useState(false);
  useEffect(() => {
    if (!filtersOpen) return;
    const onKeyDown = (event: KeyboardEvent) => {
      if (event.key !== 'Escape') return;
      if (fromDate && toDate && fromDate > toDate) return;
      event.preventDefault();
      setFiltersOpen(false);
      filtersButton.current?.focus();
    };
    window.addEventListener('keydown', onKeyDown);
    return () => window.removeEventListener('keydown', onKeyDown);
  }, [filtersOpen, fromDate, toDate]);
  const filtersButton = useRef<HTMLButtonElement>(null);
  const [dragging, setDragging] = useState<string | null>(null);
  const [dropTarget, setDropTarget] = useState<string | null>(null);
  const dragHandles = useRef(new Map<string, HTMLButtonElement>());
  // Dragging a meeting needs a mouse; a tap on its handle does nothing.
  const touch = useTouchScreen();
  const [listing, setListing] = useState<KeptListing | null>(null);
  const [activeTab, setActiveTab] = useState<'meetings' | 'commitments'>(
    'meetings',
  );
  const meetingsTabRef = useRef<HTMLButtonElement>(null);
  const commitmentsTabRef = useRef<HTMLButtonElement>(null);
  const [seriesList, setSeriesList] = useState<MeetingSeries[]>([]);
  const [activeSeriesId, setActiveSeriesId] = useState<string | null>(null);
  const [pickerOpen, setPickerOpen] = useState(false);
  const [noteReturnSeriesId, setNoteReturnSeriesId] = useState<string | null>(
    null,
  );
  const [noteReturnCommitments, setNoteReturnCommitments] = useState(false);
  const [highlightedNoteLine, setHighlightedNoteLine] = useState<{
    meetingId: string;
    revision: number;
    lineNumber: number;
    seq: number;
  } | null>(null);
  // The line a search result opened, shown while this revision is on screen.
  const [searchLine, setSearchLine] = useState<{
    meetingId: string;
    revision: number;
    hit: SearchHit;
  } | null>(null);
  const pendingSearchLine = useRef(false);
  /** What Back is called after a search result or a line of the tray. */
  const [backTo, setBackTo] = useState<'results' | 'tray' | null>(null);
  // Where the list was when a meeting opened from it, for Back.
  const listReturn = useRef<{ top: number; hit?: string } | null>(null);
  const pendingReturn = useRef<{ top: number; hit?: string } | null>(null);
  const hitButtons = useRef(new Map<string, HTMLButtonElement>());
  const linkButton = useRef<HTMLButtonElement>(null);
  const [afterKeep, setAfterKeep] = useState<AfterSessionKeep>('auto');
  const [selected, setSelected] = useState<KeptMeeting | null>(null);
  const [loading, setLoading] = useState(false);
  const [busy, setBusy] = useState(false);
  const [error, setError] = useState('');
  const [notice, setNotice] = useState('');

  // Rename state for the opened meeting.
  const [renaming, setRenaming] = useState(false);
  const [draftTitle, setDraftTitle] = useState('');
  const renameInput = useRef<HTMLInputElement>(null);
  const renameButton = useRef<HTMLButtonElement>(null);
  const [editingSpeaker, setEditingSpeaker] = useState<{
    key: string;
    speakerId: number;
  } | null>(null);

  // Delete confirmation for the opened meeting.
  const [confirmDelete, setConfirmDelete] = useState(false);
  const [deleteFailed, setDeleteFailed] = useState(false);
  const deleteButton = useRef<HTMLButtonElement>(null);
  const confirmDeleteBox = useRef<HTMLDivElement>(null);
  const detailErrorBox = useRef<HTMLParagraphElement>(null);

  // Optional collapsible folder state.
  const [creatingFolder, setCreatingFolder] = useState(false);
  const [newFolderName, setNewFolderName] = useState('');
  const newFolderInput = useRef<HTMLInputElement>(null);
  const newFolderButton = useRef<HTMLButtonElement>(null);
  const folderHeaders = useRef(new Map<string, HTMLElement>());
  const folderSelectors = useRef(new Map<string, HTMLSelectElement>());
  const meetingButtons = useRef(new Map<string, HTMLButtonElement>());
  const searchInput = useRef<HTMLInputElement>(null);
  const listHeading = useRef<HTMLHeadingElement>(null);
  const pendingListFocus = useRef<string | null>(null);
  const confirmDeleteFolderBox = useRef<HTMLDivElement>(null);
  const focusFolder = (name: string) =>
    requestAnimationFrame(() => folderHeaders.current.get(name)?.focus());
  const focusNewFolder = () =>
    requestAnimationFrame(() => newFolderButton.current?.focus());
  const [renamingFolder, setRenamingFolder] = useState<string | null>(null);
  const [draftFolderName, setDraftFolderName] = useState('');
  const renameFolderInput = useRef<HTMLInputElement>(null);
  const [confirmDeleteFolder, setConfirmDeleteFolder] = useState<string | null>(
    null,
  );
  const [collapsedFolders, setCollapsedFolders] = useState<
    Record<string, boolean>
  >({});
  const [searchCollapsed, setSearchCollapsed] = useState<
    Record<string, boolean>
  >({});

  // Export review modal for the opened meeting.
  const [exportPreview, setExportPreview] = useState<string | null>(null);
  const [exportPicker, setExportPicker] = useState<ExportPickerState>(() =>
    defaultExportPickerState(0, 0),
  );
  const [exportUpdating, setExportUpdating] = useState(false);
  const exportRequestRef = useRef(0);
  const [exportError, setExportError] = useState('');
  const [exportCopyStatus, setExportCopyStatus] = useState('');
  const exportCopyReq = useRef(0);
  const exportPre = useRef<HTMLPreElement>(null);
  const [showEchoes, setShowEchoes] = useState(false);
  const [showInlineCues, setShowInlineCues] = useState(true);
  const [transcriptQuery, setTranscriptQuery] = useState('');
  const [speakerFilter, setSpeakerFilter] = useState<string | null>(null);
  const transcriptSearchInput = useRef<HTMLInputElement>(null);
  const [citedEcho, setCitedEcho] =
    useState<KeptMeeting['transcript'][number]>();
  const exportDialog = useRef<HTMLDialogElement>(null);
  const exportButton = useRef<HTMLButtonElement>(null);

  useEffect(() => {
    setShowEchoes(false);
    setShowInlineCues(true);
    setTranscriptQuery('');
    setSpeakerFilter(null);
    setCitedEcho(undefined);
  }, [selected?.id]);

  // The meeting's local audio recording, if it has one: parts and lengths
  // only; the bytes are fetched by the player when played.
  const [audioParts, setAudioParts] = useState<AudioPart[]>([]);
  // Where recorded audio is lost, or still waits to join this meeting.
  const [unplayedAudio, setUnplayedAudio] = useState<UnplayedAudio>(NO_AUDIO);
  const [audioSeek, setAudioSeek] = useState<AudioSeekRequest | null>(null);
  const [audioPlayback, setAudioPlayback] = useState<AudioPlaybackState>({
    playing: false,
    positionMs: 0,
    activeTurnId: null,
  });
  useEffect(() => {
    setAudioParts([]);
    setUnplayedAudio(NO_AUDIO);
    setAudioSeek(null);
    setAudioPlayback({ playing: false, positionMs: 0, activeTurnId: null });
    if (!selected?.id) return;
    let live = true;
    // Together, so a notice never stands alone before its player appears.
    void Promise.all([
      keptMeetingAudioParts(selected.id).catch(() => []),
      keptMeetingMissingAudio(selected.id).catch(() => NO_AUDIO),
    ]).then(([parts, unplayed]) => {
      if (!live) return;
      setAudioParts(parts.filter((part) => part.tracks.length > 0));
      setUnplayedAudio(unplayed);
    });
    return () => {
      live = false;
    };
  }, [selected?.id]);
  const toggleTurnAudio = (
    turnId: string,
    atMs: number,
    endMs: number | null,
    isActive: boolean,
  ) =>
    setAudioSeek((last) => ({
      action: isActive ? 'pause' : 'play',
      atMs,
      endMs,
      turnId,
      request: (last?.request ?? 0) + 1,
    }));

  const listRequest = useRef(0);
  const [listReads, setListReads] = useState(0);
  const openRequestRef = useRef(0);
  const citationRequest = useRef(0);
  const transcriptSection = useRef<HTMLElement>(null);
  const handledOpenSeq = useRef(0);
  // Asking about selected lines takes the open meeting's transcript's place.
  const [selecting, setSelecting] = useState<{
    id: string;
    place?: TranscriptPlace;
  } | null>(null);
  const selectLinesButton = useRef<HTMLButtonElement>(null);
  const leavingLines = useRef<Leaving | null>(null);
  useLayoutEffect(() => {
    const leaving = leavingLines.current;
    if (selecting || !leaving) return;
    leavingLines.current = null;
    restorePlace(leaving.place, null);
    const line = leaving.line && document.getElementById(leaving.line);
    if (line) focusLine(line, null);
    else {
      selectLinesButton.current?.focus({ preventScroll: true });
      selectLinesButton.current?.scrollIntoView({ block: 'nearest' });
    }
  }, [selecting]);
  const clearSelected = () => {
    ++openRequestRef.current;
    setSelecting(null);
    setSelected(null);
  };
  const mounted = useRef(false);
  useEffect(() => {
    mounted.current = true;
    return () => {
      mounted.current = false;
      ++openRequestRef.current;
      // Strict Mode replays mount effects. Its retired read must be issued
      // again rather than left marked handled on the retained ref instance.
      handledOpenSeq.current = 0;
    };
  }, []);
  const backButton = useRef<HTMLButtonElement>(null);
  // Focus moves with the render that shows the meeting. A frame callback can
  // run before that render, and focus nothing, or after the person has moved
  // on, and turn the key meant for another button into Back.
  const pendingBackFocus = useRef(false);
  useLayoutEffect(() => {
    if (!selected || !pendingBackFocus.current) return;
    pendingBackFocus.current = false;
    backButton.current?.focus();
  }, [selected]);
  useLayoutEffect(() => {
    if (!selected || !searchLine || !pendingSearchLine.current) return;
    pendingSearchLine.current = false;
    const target = searchLineElement(selected, searchLine.hit);
    target?.scrollIntoView({ block: 'center' });
    (target ?? backButton.current)?.focus({ preventScroll: true });
  }, [selected, searchLine]);
  // The audio player loads above the transcript and would push the line away.
  useLayoutEffect(() => {
    if (!selected || !searchLine) return;
    const target = searchLineElement(selected, searchLine.hit);
    if (target && target === document.activeElement)
      target.scrollIntoView({ block: 'center' });
  }, [audioParts, unplayedAudio]);

  /** False when the list could not be read, and says so. */
  const loadResults = async (search: string) => {
    const request = ++listRequest.current;
    setLoading(true);
    setError('');
    try {
      const [next, status, seriesListing] = await Promise.all([
        keptMeetings(search.trim() || undefined),
        historyStatus().catch(() => null),
        listMeetingSeries().catch(() => null),
      ]);
      if (request !== listRequest.current) return true;
      setListing(next);
      if (seriesListing && seriesListing.availability === 'on') {
        setSeriesList(seriesListing.series);
      } else {
        setSeriesList([]);
      }
      if (status) setAfterKeep(status.afterSessionKeep);
      if (next.availability !== 'on') {
        clearSelected();
        setActiveSeriesId(null);
        setPickerOpen(false);
      }
      return true;
    } catch (problem) {
      if (request !== listRequest.current) return true;
      setError(failure(problem, 'Meetings could not be read.'));
      return false;
    } finally {
      if (request === listRequest.current) setLoading(false);
    }
  };

  // A change can finish renders after it was asked for, so the list is read for
  // the search text shown now, never the text from when the change began.
  const currentQuery = useRef(query);
  currentQuery.current = query;
  const loadList = async () => {
    if (!mounted.current) {
      onChangedAfterLeaving?.();
      return true;
    }
    // Rust does not announce every change made on this page.
    setListReads((count) => count + 1);
    return loadResults(currentQuery.current);
  };

  useEffect(() => {
    void loadResults(query);
  }, [query, refreshKey]);

  // If the currently open meeting disappeared after a refresh (e.g. Delete all
  // in Settings), close it.
  useEffect(() => {
    if (!selected || !listing) return;
    if (
      listing.availability !== 'on' ||
      (!query.trim() &&
        !listing.meetings.some((item) => item.id === selected.id))
    ) {
      if (!pendingListFocus.current) pendingListFocus.current = '__search__';
      clearSelected();
    }
  }, [listing, selected, query]);

  useEffect(() => {
    const dialog = exportDialog.current;
    if (!dialog) return;
    if (exportPreview !== null && !dialog.open) {
      dialog.showModal();
    } else if (exportPreview === null && dialog.open) {
      dialog.close();
      exportButton.current?.focus();
    }
  }, [exportPreview]);

  useEffect(() => {
    ++exportCopyReq.current;
    setExportCopyStatus('');
  }, [exportPreview, exportUpdating]);

  useEffect(() => {
    if (renaming) renameInput.current?.focus();
  }, [renaming]);

  useEffect(() => {
    if (confirmDelete) confirmDeleteBox.current?.focus();
  }, [confirmDelete]);

  useEffect(() => {
    if (creatingFolder) newFolderInput.current?.focus();
  }, [creatingFolder]);

  useEffect(() => {
    if (renamingFolder !== null) renameFolderInput.current?.focus();
  }, [renamingFolder]);

  useEffect(() => {
    if (confirmDeleteFolder !== null) confirmDeleteFolderBox.current?.focus();
  }, [confirmDeleteFolder]);

  useEffect(() => {
    if (selected || !pendingListFocus.current) return;
    const target = pendingListFocus.current;
    const back = pendingReturn.current;
    pendingListFocus.current = null;
    pendingReturn.current = null;
    if (back) {
      const button =
        (back.hit && hitButtons.current.get(back.hit)) ||
        meetingButtons.current.get(target);
      window.scrollTo({ top: back.top, behavior: 'instant' });
      if (button) {
        button.focus({ preventScroll: true });
        button.scrollIntoView({ block: 'nearest' });
        return;
      }
    }
    if (target === '__search__') {
      (searchInput.current ?? listHeading.current)?.focus();
    } else {
      (
        meetingButtons.current.get(target) ??
        searchInput.current ??
        listHeading.current
      )?.focus();
    }
  }, [selected, listing]);

  /** A result whose line can't be shown as found: reads the results again and
   * stays on them, never opening the meeting at another line. */
  const refuseResult = async (
    request: number,
    meetingId: string,
    message: string,
  ) => {
    setBusy(false);
    setBackTo(null);
    pendingListFocus.current = meetingId;
    const read = await loadList();
    if (request !== openRequestRef.current || !read) return;
    setError(message);
  };

  // The rows of the tray change above the results. The pressed result keeps
  // its place on screen, and focus in a row that left goes to the next one.
  const trayPress = useRef<HTMLElement | null>(null);
  const trayWas = useRef<{
    top?: number;
    row?: { key: string; index: number; off: boolean };
  } | null>(null);
  tray.beforeChange.current = () => {
    const active = document.activeElement;
    const key =
      active?.closest<HTMLElement>('[data-tray-row]')?.dataset.trayRow;
    trayWas.current = {
      top: trayPress.current?.isConnected
        ? trayPress.current.getBoundingClientRect().top
        : undefined,
      row: key
        ? {
            key,
            index: tray.lines.findIndex((row) => row.key === key),
            off: !!active?.classList.contains('line-tray-off'),
          }
        : undefined,
    };
  };
  useLayoutEffect(() => {
    const was = trayWas.current;
    const press = trayPress.current;
    trayWas.current = null;
    trayPress.current = null;
    if (!was || selected || activeSeriesId) return;
    if (was.top !== undefined && press?.isConnected)
      window.scrollBy({
        top: press.getBoundingClientRect().top - was.top,
        behavior: 'instant',
      });
    if (!was.row || tray.holds(was.row.key)) return;
    const rows = document.querySelectorAll<HTMLElement>('[data-tray-row]');
    const next = rows[Math.min(was.row.index, rows.length - 1)];
    (
      next?.querySelector<HTMLElement>(
        was.row.off ? '.line-tray-off' : '.history-hit',
      ) ??
      document.getElementById('line-tray-heading') ??
      searchInput.current
    )?.focus();
  }, [tray.lines]);

  /** One press does one thing: the second click of a double click is dropped
   * wherever it lands, and a key pressed twice on the same control is too. */
  const trayKeys = useRef({ on: '', until: 0 });
  const meantForTray = (on: string, event: React.MouseEvent) => {
    if (event.detail) dropSecondPress(event.nativeEvent);
    else if (
      trayKeys.current.on === on &&
      performance.now() < trayKeys.current.until
    )
      return false;
    trayKeys.current = { on, until: performance.now() + KEYS_QUIET_MS };
    return true;
  };
  const traySettled = () => {
    settle();
    trayKeys.current.until = performance.now() + KEYS_QUIET_MS;
  };
  /** The result whose press found the tray full. */
  const [trayFullAt, setTrayFullAt] = useState<string | null>(null);
  useEffect(() => setTrayFullAt(null), [tray.lines, query]);

  const toggleTray = async (
    meetingId: string,
    revision: number,
    hit: SearchHit,
    event: React.MouseEvent<HTMLButtonElement>,
  ) => {
    const key = searchHitKey(meetingId, hit.place);
    if (busy || !meantForTray(key, event)) return;
    trayPress.current = event.currentTarget;
    const row = tray.find(meetingId, revision, hit);
    if (row) {
      tray.takeOff(row.key);
      setNotice('Taken off the tray.');
      return;
    }
    const request = openRequestRef.current;
    const answer = await tray.add(meetingId, revision, hit);
    traySettled();
    if (!mounted.current || request !== openRequestRef.current) return;
    switch (answer.is) {
      case 'added':
        setNotice(`Added to the tray. ${answer.count} of ${TRAY_LIMIT} lines.`);
        break;
      case 'full':
        setTrayFullAt(key);
        setNotice(TRAY_FULL);
        break;
      case 'changed':
        await refuseResult(
          request,
          meetingId,
          `“${answer.title}” changed after this search, so the line was not added. These results are up to date.`,
        );
        break;
      case 'refused':
        await refuseResult(request, meetingId, answer.message);
        break;
    }
  };

  const openMeeting = async (
    meetingId: string,
    noteTarget?: {
      revision: number;
      lineNumber?: number;
      transcriptLineIndex?: number;
      fromSeriesId?: string;
      fromCommitments?: boolean;
      /** The meeting changed, so the cited line was not opened. */
      onRefused?: () => void;
    },
    fromList?: {
      result?: { revision: number; hit: SearchHit };
      tray?: TrayLine;
    },
  ) => {
    const request = ++openRequestRef.current;
    const result = fromList?.result;
    listReturn.current = fromList
      ? {
          top: window.scrollY,
          hit: fromList.tray
            ? trayRowKey(fromList.tray.key)
            : result && searchHitKey(meetingId, result.hit.place),
        }
      : null;
    setBackTo(fromList?.tray ? 'tray' : result ? 'results' : null);
    setSearchLine(null);
    setSelecting(null);
    setBusy(true);
    setError('');
    setNotice('');
    setRenaming(false);
    setEditingSpeaker(null);
    setConfirmDelete(false);
    setDeleteFailed(false);
    setPickerOpen(false);
    setActiveSeriesId(null);
    setNoteReturnSeriesId(noteTarget?.fromSeriesId ?? null);
    setNoteReturnCommitments(Boolean(noteTarget?.fromCommitments));
    setHighlightedNoteLine(null);
    try {
      const meeting = await openKeptMeeting(meetingId);
      if (request !== openRequestRef.current) return;
      // Found again in what was just read, never opened where it used to be.
      const trayLine = fromList?.tray && lineNow(fromList.tray, meeting);
      if (trayLine === null) {
        setBackTo(null);
        await tray.check();
        return;
      }
      if (result && meeting.revision !== result.revision) {
        await refuseResult(
          request,
          meetingId,
          `“${meeting.title}” changed after this search, so it was not opened. These results are up to date.`,
        );
        return;
      }
      if (
        noteTarget?.transcriptLineIndex !== undefined &&
        meeting.revision !== noteTarget.revision
      ) {
        const read = await loadList();
        if (request !== openRequestRef.current || !read) return;
        setError(
          `“${meeting.title}” changed after this list was read, so it was not opened. Check the list and choose again.`,
        );
        noteTarget.onRefused?.();
        return;
      }
      setSelected(meeting);
      setDraftTitle(meeting.title);
      const foundHit = trayLine ? trayHit(trayLine) : result?.hit;
      if (foundHit) {
        setSearchLine({
          meetingId: meeting.id,
          revision: meeting.revision,
          hit: foundHit,
        });
        pendingSearchLine.current = true;
      } else if (noteTarget?.transcriptLineIndex !== undefined) {
        const lineIndex = noteTarget.transcriptLineIndex;
        requestAnimationFrame(() =>
          requestAnimationFrame(() => {
            if (request !== openRequestRef.current) return;
            const target = document.getElementById(
              `saved-transcript-${meeting.id}-${meeting.revision}-saved-line-${lineIndex}`,
            );
            if (target) {
              target.scrollIntoView({ block: 'center' });
              target.focus({ preventScroll: true });
            } else {
              backButton.current?.focus();
            }
          }),
        );
      } else if (
        noteTarget?.lineNumber !== undefined &&
        meeting.revision === noteTarget.revision
      ) {
        const lineNumber = noteTarget.lineNumber;
        setHighlightedNoteLine({
          meetingId: meeting.id,
          revision: meeting.revision,
          lineNumber,
          seq: Date.now(),
        });
        requestAnimationFrame(() =>
          requestAnimationFrame(() => {
            if (request !== openRequestRef.current) return;
            const target = document.querySelector<HTMLElement>(
              `.saved-meeting-notes:not(.saved-notes-regeneration) [data-note-line="${lineNumber}"]`,
            );
            if (target) {
              target.scrollIntoView({ block: 'center' });
              target.focus({ preventScroll: true });
            } else {
              backButton.current?.focus();
            }
          }),
        );
      } else if (noteTarget) {
        if (
          noteTarget.lineNumber !== undefined &&
          meeting.revision !== noteTarget.revision
        ) {
          setNotice(
            noteTarget.fromCommitments
              ? 'These meeting notes changed since that commitment was listed. Review the latest notes below.'
              : 'These meeting notes changed since the series was read. Review the latest notes below.',
          );
        }
        requestAnimationFrame(() =>
          requestAnimationFrame(() => {
            if (request !== openRequestRef.current) return;
            const heading =
              document.querySelector<HTMLElement>(
                '.saved-meeting-notes:not(.saved-notes-regeneration) h2',
              ) ?? backButton.current;
            heading?.scrollIntoView({ block: 'start' });
            heading?.focus({ preventScroll: true });
          }),
        );
      } else {
        pendingBackFocus.current = true;
      }
    } catch (problem) {
      if (request !== openRequestRef.current) return;
      const message = failure(problem, 'That meeting could not be opened.');
      if (result) await refuseResult(request, meetingId, message);
      else if (fromList?.tray) {
        setBackTo(null);
        // The tray says why the line left. If it reads now, so does this.
        await tray.check();
        if (request === openRequestRef.current && tray.holds(fromList.tray.key))
          setError(message);
      } else setError(message);
    } finally {
      if (request === openRequestRef.current) setBusy(false);
    }
  };

  useEffect(() => {
    if (!openRequest || openRequest.seq <= handledOpenSeq.current) return;
    handledOpenSeq.current = openRequest.seq;
    if (openRequest.series) {
      clearSelected();
      setActiveSeriesId(openRequest.series);
      return;
    }
    void openMeeting(openRequest.id, openRequest.target);
  }, [openRequest]);

  // Summary responses cannot safely supply a revision for cached full content:
  // a notes edit may have committed between the two commands.
  const refreshSelectedContent = async (
    meetingId: string,
    generation: number,
  ) => {
    if (generation !== openRequestRef.current) return;
    const updated = await openKeptMeeting(meetingId);
    if (generation !== openRequestRef.current) return;
    setSelected((current) =>
      generation === openRequestRef.current &&
      current?.id === meetingId &&
      current.id === updated.id &&
      updated.revision >= current.revision
        ? updated
        : current,
    );
  };

  /** Resolves to what to tell the person if the mark was left as it is. */
  const changeLineMark = async (index: number, marked: boolean) => {
    if (!selected) return;
    const generation = openRequestRef.current;
    setBusy(true);
    try {
      await setKeptLineMark(selected.id, selected.revision, index, marked);
    } catch (problem) {
      // Read again, so that the next try is against what is saved now.
      await refreshSelectedContent(selected.id, generation).catch(() => {});
      return failure(problem, 'The mark could not be changed.');
    } finally {
      if (generation === openRequestRef.current) setBusy(false);
    }
  };

  const pictureOwner = selected?.id;
  const readPictures = () =>
    new ScreenPictures((screen) =>
      keptScreenPicture(pictureOwner ?? '', screen),
    );
  // Counts the removals that did not finish: files can be gone all the same.
  const [pictureReads, setPictureReads] = useState(0);
  const pictures = useMemo(readPictures, [pictureOwner, pictureReads]);
  const screens = selected?.screens;
  const picturedScreens = useMemo(() => pictured(screens ?? []), [screens]);
  const [shownPicture, setShownPicture] = useState<string | null>(null);
  const pictureOpener = useRef<{ from: HTMLElement; place: string }>(null);
  const [openPicture] = useState(() => (screen: string, from: HTMLElement) => {
    // Kept as words: once its picture is removed, `from` is in no page.
    pictureOpener.current = {
      from,
      place: from.closest('.screen-strip') ? '.screen-strip' : '.transcript',
    };
    setShownPicture(screen);
  });
  // Back to where it was opened, or to the last one shown there.
  const leavePicture = (last: string | undefined) => {
    const opener = pictureOpener.current;
    const picture = document.querySelector<HTMLElement>(
      `${opener?.place} [data-picture="${last}"]`,
    );
    const target =
      picture ??
      (opener?.from.isConnected ? opener.from : null) ??
      document.querySelector<HTMLElement>('#saved-meeting-transcript h2');
    focusQuietly(target, { preventScroll: true });
    target?.scrollIntoView({ block: 'nearest', inline: 'nearest' });
  };

  // The revision a removed screen left, for what is typed in Ask.
  const [screensRemovedAt, setScreensRemovedAt] = useState<number>();
  /** Resolves to what to tell the person if nothing was removed. */
  const removeScreens = async (screen?: string) => {
    if (!selected) return;
    const { id: meetingId, revision } = selected;
    const generation = openRequestRef.current;
    setBusy(true);
    try {
      const updated = await removeKeptScreens(meetingId, revision, screen);
      if (generation === openRequestRef.current) {
        pictures.keepOnly(updated.screens ?? []);
        setScreensRemovedAt(updated.revision);
        setSelected((current) =>
          current?.id === meetingId && updated.revision >= current.revision
            ? updated
            : current,
        );
      }
      void loadList();
    } catch (problem) {
      // Read again, so that the next try is against what is saved now.
      let now = revision;
      try {
        const saved = await openKeptMeeting(meetingId);
        now = saved.revision;
        if (generation === openRequestRef.current)
          setSelected((current) =>
            current?.id === meetingId && saved.revision >= current.revision
              ? saved
              : current,
          );
      } catch {
        // The refusal below still says that nothing was removed.
      }
      if (generation === openRequestRef.current)
        setPictureReads((count) => count + 1);
      return now === revision
        ? `Not removed. ${failure(problem, 'Try again.')}`
        : 'Not removed: this meeting changed since the page was read. It is shown now as it is saved.';
    } finally {
      if (generation === openRequestRef.current) setBusy(false);
    }
  };

  const submitRename = async () => {
    if (!selected) return;
    const generation = openRequestRef.current;
    setBusy(true);
    setError('');
    try {
      const updated = await renameKeptMeeting(selected.id, draftTitle);
      await refreshSelectedContent(updated.id, generation);
      if (generation !== openRequestRef.current) return void loadList();
      setDraftTitle(updated.title);
      setRenaming(false);
      setNotice(`Renamed to “${updated.title}”.`);
      requestAnimationFrame(() => renameButton.current?.focus());
      await loadList();
    } catch (problem) {
      if (generation !== openRequestRef.current) return;
      setError(failure(problem, 'The meeting could not be renamed.'));
      requestAnimationFrame(() => detailErrorBox.current?.focus());
    } finally {
      if (generation === openRequestRef.current) setBusy(false);
    }
  };

  const submitSpeakerRename = async (speakerId: number, name: string) => {
    if (!selected) return;
    const generation = openRequestRef.current;
    setBusy(true);
    setError('');
    try {
      const updated = await renameKeptMeetingSpeaker(
        selected.id,
        speakerId,
        name,
      );
      if (generation !== openRequestRef.current) return;
      setSelected((current) =>
        generation === openRequestRef.current &&
        current?.id === updated.id &&
        updated.revision >= current.revision
          ? updated
          : current,
      );
      setEditingSpeaker(null);
      const resolved =
        updated.speakerNames?.[speakerId] ?? `Speaker ${speakerId + 1}`;
      setNotice(`Speaker updated to “${resolved}”.`);
      await loadList();
    } catch (problem) {
      if (generation !== openRequestRef.current) return;
      throw new Error(failure(problem, 'The speaker could not be renamed.'));
    } finally {
      if (generation === openRequestRef.current) setBusy(false);
    }
  };

  /** Joins or splits speakers on the open meeting (labels only). */
  const changeSpeakerMerge = async (
    change: (id: string) => Promise<KeptMeeting>,
    describe: (updated: KeptMeeting) => string,
    fallback: string,
  ) => {
    if (!selected) return;
    const generation = openRequestRef.current;
    setBusy(true);
    setError('');
    try {
      const updated = await change(selected.id);
      if (generation !== openRequestRef.current) return;
      setSelected((current) =>
        generation === openRequestRef.current &&
        current?.id === updated.id &&
        updated.revision >= current.revision
          ? updated
          : current,
      );
      setEditingSpeaker(null);
      setNotice(describe(updated));
      // Search results hold the meeting's revision, which this changed.
      await loadList();
    } catch (problem) {
      if (generation !== openRequestRef.current) return;
      throw new Error(failure(problem, fallback));
    } finally {
      if (generation === openRequestRef.current) setBusy(false);
    }
  };

  const submitSpeakerMerge = (speakerId: number, intoSpeakerId: number) =>
    changeSpeakerMerge(
      (id) => mergeKeptMeetingSpeaker(id, speakerId, intoSpeakerId),
      (updated) =>
        `Speaker ${speakerId + 1} now shows as “${speakerLabel(
          speakerId,
          updated.speakerNames,
          updated.speakerMerges,
        )}”. Open the speaker to split them again.`,
      'Those speakers could not be joined.',
    );

  const submitSpeakerSplit = (speakerId: number) =>
    changeSpeakerMerge(
      (id) => unmergeKeptMeetingSpeaker(id, speakerId),
      (updated) =>
        `Split “${speakerLabel(
          speakerId,
          updated.speakerNames,
          updated.speakerMerges,
        )}” back out.`,
      'That speaker could not be split.',
    );

  const toggleArchived = async (meetingId: string, archived: boolean) => {
    const generation = openRequestRef.current;
    setBusy(true);
    setError('');
    try {
      const updated = await setKeptMeetingArchived(meetingId, archived);
      await refreshSelectedContent(updated.id, generation);
      if (generation !== openRequestRef.current) return;
      setNotice(
        archived
          ? `Archived “${updated.title}”.`
          : `Unarchived “${updated.title}”.`,
      );
      await loadList();
    } catch (problem) {
      if (generation !== openRequestRef.current) return;
      setError(
        failure(
          problem,
          archived
            ? 'The meeting could not be archived.'
            : 'The meeting could not be unarchived.',
        ),
      );
    } finally {
      if (generation === openRequestRef.current) setBusy(false);
    }
  };

  /** One press, one change: see `toggleShared`. */
  const sharing = useRef(false);
  const sharedQuietUntil = useRef(0);
  /** Lets AI apps read this meeting, or stops that. The tick shows what
   * Rust answered, never the press: a refusal leaves it as the file is. */
  const toggleShared = async (meetingId: string, shared: boolean) => {
    if (busy || sharing.current || performance.now() < sharedQuietUntil.current)
      return;
    sharing.current = true;
    const generation = openRequestRef.current;
    setBusy(true);
    setError('');
    try {
      const updated = await setKeptMeetingSharedWithAiApps(meetingId, shared);
      await refreshSelectedContent(updated.id, generation);
      if (generation !== openRequestRef.current) return;
      setNotice(
        shared
          ? `AI apps can read “${updated.title}”.`
          : `AI apps can no longer read “${updated.title}”.`,
      );
      await loadList();
    } catch (problem) {
      if (generation !== openRequestRef.current) return;
      // Show what is saved now. A meeting that was deleted meanwhile is
      // closed by the list that no longer has it, and the list says why.
      await refreshSelectedContent(meetingId, generation).catch(() => {});
      await loadList().catch(() => {});
      setError(
        failure(
          problem,
          shared
            ? 'The meeting could not be shared with AI apps, so they cannot read it.'
            : 'Sharing could not be stopped, so AI apps can still read the meeting.',
        ),
      );
    } finally {
      sharing.current = false;
      sharedQuietUntil.current = performance.now() + SETTLE_MS;
      // Also when the meeting was closed meanwhile, as one that was deleted
      // is: nothing else would let the list be used again.
      setBusy(false);
    }
  };

  // Where focus returns after a move: the meeting's handle, or on a touch
  // screen, which has none, the first of its Move buttons that can be used.
  const organizeControl = (meetingId: string) =>
    dragHandles.current.get(meetingId) ??
    document.querySelector<HTMLElement>(
      `[data-organizes="${CSS.escape(meetingId)}"] button:not(:disabled)`,
    );
  const positionMeeting = async (
    meetingId: string,
    folder: string | null,
    anchorId: string | null,
    placement: 'before' | 'after',
  ) => {
    if (busy) return;
    setBusy(true);
    setError('');
    setDragging(null);
    setDropTarget(null);
    try {
      await positionKeptMeeting(meetingId, folder, anchorId, placement);
      await loadList();
      setNotice(
        `Meeting moved ${anchorId ? placement + ' the selected meeting' : 'to the end of ' + (folder ?? 'Unfiled')}.`,
      );
      requestAnimationFrame(() =>
        (
          organizeControl(meetingId) ??
          folderHeaders.current.get(folder ?? '') ??
          newFolderButton.current
        )?.focus(),
      );
    } catch (problem) {
      setError(failure(problem, 'The meeting could not be moved. Try again.'));
      requestAnimationFrame(() => organizeControl(meetingId)?.focus());
    } finally {
      setBusy(false);
    }
  };

  const dropMeeting = (
    event: React.DragEvent,
    folder: string | null,
    anchorId: string | null = null,
  ) => {
    event.preventDefault();
    event.stopPropagation();
    if (
      !busy &&
      dragging &&
      dragging !== anchorId &&
      event.dataTransfer.getData('application/x-talkqte-meeting-id') ===
        dragging
    ) {
      void positionMeeting(dragging, folder, anchorId, 'before');
    }
    setDragging(null);
    setDropTarget(null);
  };

  const confirmDeleteMeeting = async () => {
    if (!selected) return;
    const generation = openRequestRef.current;
    const title = selected.title;
    setBusy(true);
    setError('');
    setDeleteFailed(false);
    pendingListFocus.current = '__search__';
    try {
      await deleteKeptMeeting(selected.id);
      onDeleted?.(selected.id);
      if (generation !== openRequestRef.current) {
        // An event-driven refresh may already have closed the deleted meeting;
        // still announce the deletion and finish cleanup cleanly.
        setBusy(false);
        setConfirmDelete(false);
        setDeleteFailed(false);
        setRenaming(false);
        setNotice(`Deleted “${title}”.`);
        await loadList();
        return;
      }
      clearSelected();
      setBusy(false);
      setConfirmDelete(false);
      setDeleteFailed(false);
      setRenaming(false);
      setNotice(`Deleted “${title}”.`);
      await loadList();
    } catch (problem) {
      pendingListFocus.current = null;
      if (generation !== openRequestRef.current) return;
      setDeleteFailed(true);
      setError(failure(problem, 'The meeting could not be deleted.'));
      requestAnimationFrame(() => detailErrorBox.current?.focus());
    } finally {
      if (generation === openRequestRef.current) setBusy(false);
    }
  };

  const openExport = async () => {
    if (!selected) return;
    const req = ++exportRequestRef.current;
    setBusy(true);
    setError('');
    setExportError('');
    setExportPicker(
      defaultExportPickerState(
        selected.cues.length,
        selected.transcript.length,
      ),
    );
    try {
      const markdown = await keptMeetingExportPreview(selected.id);
      if (req === exportRequestRef.current) setExportPreview(markdown);
    } catch (problem) {
      if (req === exportRequestRef.current) {
        setError(failure(problem, 'Could not prepare the export.'));
      }
    } finally {
      if (req === exportRequestRef.current) setBusy(false);
    }
  };

  const updateExportSelection = async (next: ExportPickerState) => {
    if (!selected) return;
    const req = ++exportRequestRef.current;
    setExportPicker(next);
    setExportUpdating(true);
    setExportError('');
    try {
      const markdown = await keptMeetingExportPreview(
        selected.id,
        toExportSelection(next),
      );
      if (req === exportRequestRef.current) setExportPreview(markdown);
    } catch (problem) {
      if (req === exportRequestRef.current) {
        setExportError(
          failure(
            problem,
            'The export could not be updated. Nothing was saved.',
          ),
        );
      }
    } finally {
      if (req === exportRequestRef.current) setExportUpdating(false);
    }
  };

  const copyExport = async () => {
    if (!exportPreview?.trim()) return;
    const req = ++exportCopyReq.current;
    setExportCopyStatus('');
    const status = await copyMarkdownToClipboard(
      exportPreview,
      exportPre.current,
    );
    if (req === exportCopyReq.current) setExportCopyStatus(status);
  };

  const saveExport = async () => {
    setBusy(true);
    setExportError('');
    try {
      if (await exportKeptMeeting()) {
        setExportPreview(null);
        setNotice('Export saved.');
      }
    } catch (problem) {
      setExportError(failure(problem, 'Could not save the export.'));
    } finally {
      setBusy(false);
    }
  };

  const submitCreateFolder = async () => {
    setBusy(true);
    setError('');
    try {
      const updated = await createMeetingFolder(newFolderName);
      const createdName = updated[updated.length - 1] ?? newFolderName.trim();
      setCreatingFolder(false);
      setNewFolderName('');
      setNotice(`Created folder “${createdName}”.`);
      await loadList();
      focusFolder(createdName);
    } catch (problem) {
      setError(failure(problem, 'The folder could not be created.'));
    } finally {
      setBusy(false);
    }
  };

  const submitRenameFolder = async () => {
    if (!renamingFolder) return;
    const oldName = renamingFolder;
    setBusy(true);
    setError('');
    try {
      const updated = await renameMeetingFolder(oldName, draftFolderName);
      const nextName =
        updated.find(
          (f) =>
            f.toLowerCase() ===
            draftFolderName.trim().replace(/\s+/g, ' ').toLowerCase(),
        ) ?? draftFolderName.trim();
      setCollapsedFolders((prev) => {
        if (!Object.hasOwn(prev, oldName)) return prev;
        const next = { ...prev };
        next[nextName] = prev[oldName];
        if (nextName !== oldName) delete next[oldName];
        return next;
      });
      setRenamingFolder(null);
      setDraftFolderName('');
      setNotice(`Renamed folder to “${nextName}”.`);
      await loadList();
      focusFolder(nextName);
    } catch (problem) {
      setError(failure(problem, 'The folder could not be renamed.'));
    } finally {
      setBusy(false);
    }
  };

  const submitDeleteFolder = async () => {
    if (!confirmDeleteFolder) return;
    const target = confirmDeleteFolder;
    setBusy(true);
    setError('');
    try {
      await deleteMeetingFolder(target);
      setCollapsedFolders((prev) => {
        if (!Object.hasOwn(prev, target)) return prev;
        const next = { ...prev };
        delete next[target];
        return next;
      });
      setConfirmDeleteFolder(null);
      setNotice(
        `Deleted folder “${target}”. Any meetings inside moved to the top.`,
      );
      await loadList();
      focusNewFolder();
    } catch (problem) {
      setError(failure(problem, 'The folder could not be deleted.'));
    } finally {
      setBusy(false);
    }
  };

  const moveMeeting = async (meetingId: string, folder: string | null) => {
    const generation = openRequestRef.current;
    setBusy(true);
    setError('');
    try {
      const updated = await setKeptMeetingFolder(meetingId, folder);
      await refreshSelectedContent(updated.id, generation);
      if (generation !== openRequestRef.current) return void loadList();
      setNotice(
        updated.folder
          ? `Moved to “${updated.folder}”.`
          : 'Moved to Unfiled / Top.',
      );
      await loadList();
    } catch (problem) {
      if (generation !== openRequestRef.current) return;
      setError(failure(problem, 'The meeting could not be moved.'));
    } finally {
      if (generation === openRequestRef.current) setBusy(false);
      requestAnimationFrame(() =>
        folderSelectors.current.get(meetingId)?.focus(),
      );
    }
  };

  const folders = listing?.folders ?? [];

  if (activeSeriesId) {
    return (
      <MeetingSeriesView
        seriesId={activeSeriesId}
        refreshKey={refreshKey}
        onBack={() => {
          setActiveSeriesId(null);
          pendingListFocus.current = '__search__';
          void loadList();
        }}
        onOpenMeetingNotes={(target: NoteJumpTarget) => {
          void openMeeting(target.meetingId, {
            revision: target.revision,
            lineNumber: target.lineNumber,
            transcriptLineIndex: target.transcriptLineIndex,
            fromSeriesId: activeSeriesId,
          });
        }}
        onSeriesDissolved={(dissolvedId, msg) => {
          setActiveSeriesId(null);
          setNotice(msg);
          onSeriesDissolved?.(dissolvedId);
          pendingListFocus.current = '__search__';
          void loadList();
        }}
        onSeriesInvalidated={(invalidId, msg) => {
          onSeriesInvalidated?.(invalidId, msg);
          void loadList();
        }}
        call={callChoice}
      />
    );
  }

  if (selected) {
    const audioNotices = unplayedAudioTexts(
      unplayedAudio,
      Boolean(selected.gaps?.length),
    ).map((text) => (
      <p className="history-help" key={text}>
        {text}
      </p>
    ));
    const both = selected.sources === 'both';
    const focusTranscriptLine = (index: number) => {
      const line = selected.transcript[index];
      if (!line) return;
      const request = ++citationRequest.current;
      const generation = openRequestRef.current;
      setSearchLine(null);
      setSelecting(null);
      setCitedEcho(line.echo ? line : undefined);
      setTranscriptQuery('');
      setSpeakerFilter(null);
      requestAnimationFrame(() => {
        // Read here: the transcript is back if lines were being selected.
        const section = transcriptSection.current;
        requestAnimationFrame(() => {
          if (
            request !== citationRequest.current ||
            generation !== openRequestRef.current ||
            !section ||
            section !== transcriptSection.current
          )
            return;
          const target = document.getElementById(
            `saved-transcript-${selected.id}-${selected.revision}-saved-line-${index}`,
          );
          if (!target || !section.contains(target)) return;
          target.scrollIntoView({ block: 'center' });
          target.focus({ preventScroll: true });
        });
      });
    };
    const foundLine =
      searchLine?.meetingId === selected.id &&
      searchLine.revision === selected.revision
        ? searchLine.hit
        : null;
    const foundAt = (place: SearchHit['place']) =>
      foundLine?.place === place ? foundLine.line : undefined;
    const foundTranscriptLine = foundAt('transcript') ?? foundAt('speaker');
    const foundNoteLine = foundAt('meetingNotes');
    const foundOwnNoteLine = foundAt('notes');
    const ownNoteLines =
      foundOwnNoteLine === undefined ? [] : selected.notes.split('\n');
    const memberSeries = seriesList.filter((s) =>
      s.meetingIds.includes(selected.id),
    );
    const returnSeries = noteReturnSeriesId
      ? (seriesList.find((s) => s.id === noteReturnSeriesId) ?? null)
      : null;
    return (
      <div className="history">
        <div className="history-detail-bar">
          <div className="history-actions">
            <button
              ref={backButton}
              type="button"
              className="secondary-button"
              disabled={busy}
              onClick={() => {
                pendingListFocus.current = selected.id;
                pendingReturn.current = listReturn.current;
                clearSelected();
                setNoteReturnSeriesId(null);
                setNoteReturnCommitments(false);
                setHighlightedNoteLine(null);
                setRenaming(false);
                setEditingSpeaker(null);
                setConfirmDelete(false);
                setDeleteFailed(false);
                setError('');
              }}
            >
              <ArrowLeft size={16} />
              {backTo ? `Back to ${backTo}` : 'Back to meetings'}
            </button>
            {noteReturnCommitments && (
              <button
                type="button"
                className="secondary-button"
                disabled={busy}
                onClick={() => {
                  clearSelected();
                  setNoteReturnCommitments(false);
                  setNoteReturnSeriesId(null);
                  setHighlightedNoteLine(null);
                  setActiveTab('commitments');
                  void loadList();
                  requestAnimationFrame(() =>
                    commitmentsTabRef.current?.focus(),
                  );
                }}
              >
                <ArrowLeft size={16} />
                Back to commitments
              </button>
            )}
            {returnSeries && (
              <button
                type="button"
                className="secondary-button"
                disabled={busy}
                onClick={() => {
                  const targetSeries = returnSeries.id;
                  clearSelected();
                  setNoteReturnSeriesId(null);
                  setHighlightedNoteLine(null);
                  setActiveSeriesId(targetSeries);
                }}
              >
                <ArrowLeft size={16} />
                Back to {returnSeries.name}
              </button>
            )}
          </div>
        </div>

        <header className="history-detail-head">
          {renaming ? (
            <form
              className="history-rename"
              onSubmit={(event) => {
                event.preventDefault();
                void submitRename();
              }}
            >
              <label className="history-field" htmlFor={`${id}-rename`}>
                Meeting title
                <input
                  ref={renameInput}
                  id={`${id}-rename`}
                  type="text"
                  value={draftTitle}
                  maxLength={200}
                  disabled={busy}
                  onChange={(event) => setDraftTitle(event.target.value)}
                  onKeyDown={(event) => {
                    if (event.key === 'Escape' && !busy) {
                      event.preventDefault();
                      setRenaming(false);
                      setDraftTitle(selected.title);
                      setError('');
                      requestAnimationFrame(() =>
                        renameButton.current?.focus(),
                      );
                    }
                  }}
                />
              </label>
              <div className="history-actions">
                <button
                  type="submit"
                  className="primary-button"
                  disabled={busy || !draftTitle.trim()}
                >
                  Save title
                </button>
                <button
                  type="button"
                  className="secondary-button"
                  disabled={busy}
                  onClick={() => {
                    setRenaming(false);
                    setDraftTitle(selected.title);
                    setError('');
                    requestAnimationFrame(() => renameButton.current?.focus());
                  }}
                >
                  Cancel
                </button>
              </div>
            </form>
          ) : (
            <h1
              id="saved-meeting-title"
              tabIndex={-1}
              className={
                foundLine?.place === 'title' ? 'is-found-line' : undefined
              }
            >
              {selected.title}
            </h1>
          )}
          <p className="history-meta">
            <span>{meetingDate(selected.startedAtMs)}</span>
            <span>{minutes(selected.durationMs)}</span>
            <span>{sourceDescription(selected)}</span>
            {selected.transcribedBy && (
              <span>Transcribed by {selected.transcribedBy}</span>
            )}
            {questionsAskedText(selected) && (
              <span>{questionsAskedText(selected)}</span>
            )}
            {selected.archived && <span className="history-tag">Archived</span>}
            {aiApps?.on && selected.sharedWithAiApps && (
              <span className="history-tag">{AI_APPS_MARK}</span>
            )}
          </p>
          {selected.endedAutomatically && (
            <p className="history-ended-automatically">
              {selected.endedAutomatically}
            </p>
          )}
          {selected.transcript.length > 0 && (
            <button
              type="button"
              className="text-button history-view-transcript"
              onClick={() => {
                ++citationRequest.current;
                setCitedEcho(undefined);
                const section = transcriptSection.current;
                section?.scrollIntoView({ block: 'start' });
                // The keyboard goes on from the transcript, not from up here.
                section
                  ?.querySelector<HTMLElement>('h2')
                  ?.focus({ preventScroll: true });
              }}
            >
              View transcript
            </button>
          )}
          {/* The title and what the meeting is come before what can be done with
              it. This is the order in the page, so the eye, Tab and a screen
              reader all meet the same one at every width. */}
          <div className="history-actions history-detail-actions">
            <button
              ref={linkButton}
              type="button"
              className="secondary-button"
              disabled={busy || listing?.availability !== 'on'}
              // A key held on Close comes here with the focus.
              onKeyDown={dropHeldPresses}
              onClick={() => {
                setRenaming(false);
                setConfirmDelete(false);
                setError('');
                setPickerOpen(true);
              }}
            >
              <Link2 size={15} aria-hidden="true" />
              Link meetings
            </button>
            {!renaming && (
              <button
                ref={renameButton}
                type="button"
                className="secondary-button"
                disabled={busy}
                onClick={() => {
                  setDraftTitle(selected.title);
                  setConfirmDelete(false);
                  setDeleteFailed(false);
                  setError('');
                  setRenaming(true);
                }}
              >
                <Pencil size={15} />
                Rename
              </button>
            )}
            <button
              ref={exportButton}
              type="button"
              className="secondary-button"
              disabled={busy}
              onClick={() => void openExport()}
            >
              <ArrowUpRight size={16} />
              Export Markdown…
            </button>
            <button
              type="button"
              className="secondary-button"
              disabled={busy}
              onClick={() =>
                void toggleArchived(selected.id, !selected.archived)
              }
            >
              {selected.archived ? 'Unarchive' : 'Archive'}
            </button>
            {!confirmDelete && (
              <button
                ref={deleteButton}
                type="button"
                className="secondary-button history-danger"
                disabled={busy || deletionWaits}
                aria-describedby={
                  deletionWaits ? `${id}-delete-waits` : undefined
                }
                onClick={() => {
                  setRenaming(false);
                  setDeleteFailed(false);
                  setError('');
                  setConfirmDelete(true);
                }}
              >
                <Trash2 size={15} />
                Delete meeting…
              </button>
            )}
          </div>
          {deletionWaits && !confirmDelete && (
            <p className="history-help" id={`${id}-delete-waits`}>
              {DELETE_WHILE_LIVE}
            </p>
          )}

          <p className="visually-hidden" role="status">
            {notice}
          </p>

          {error && (
            <p ref={detailErrorBox} tabIndex={-1} role="alert">
              {error}
            </p>
          )}

          {confirmDelete && (
            <div
              ref={confirmDeleteBox}
              tabIndex={-1}
              className="history-confirm"
              role="group"
              aria-labelledby={`${id}-delete-title`}
              onKeyDown={(event) => {
                if (event.key === 'Escape' && !busy) {
                  event.preventDefault();
                  setConfirmDelete(false);
                  setDeleteFailed(false);
                  setError('');
                  requestAnimationFrame(() => deleteButton.current?.focus());
                }
              }}
            >
              <p id={`${id}-delete-title`}>
                Delete “{selected.title}” from {thisDevice(platform)}? This
                cannot be undone.
                {selected.id === followUpWarningId &&
                  ' This also clears your uncopied follow-up edits.'}
              </p>
              {deletionWaits && (
                <p className="history-help">{DELETE_WHILE_LIVE}</p>
              )}
              <div className="history-actions">
                <button
                  type="button"
                  className="secondary-button history-danger"
                  disabled={busy || deletionWaits}
                  onClick={() => void confirmDeleteMeeting()}
                >
                  {deleteFailed ? 'Retry delete' : 'Delete meeting'}
                </button>
                <button
                  type="button"
                  className="secondary-button"
                  disabled={busy}
                  onClick={() => {
                    setConfirmDelete(false);
                    setDeleteFailed(false);
                    setError('');
                    requestAnimationFrame(() => deleteButton.current?.focus());
                  }}
                >
                  Cancel
                </button>
              </div>
            </div>
          )}
          {aiApps?.on && (
            <label
              className="history-check history-ai-apps"
              // A held Space or Enter does not press it again and again.
              onKeyDown={dropHeldPresses}
            >
              <input
                type="checkbox"
                checked={!!selected.sharedWithAiApps}
                aria-describedby={`${id}-ai-apps-help`}
                onChange={(event) =>
                  void toggleShared(selected.id, event.target.checked)
                }
              />
              <span>{AI_APPS_CAN_READ}</span>
            </label>
          )}
          {aiApps?.on && (
            <p className="history-help" id={`${id}-ai-apps-help`}>
              {selected.sharedWithAiApps
                ? 'Every AI app connected to TalkQTE on this computer can read it. What was read cannot be taken back.'
                : 'Ticking this shares it with every AI app connected to TalkQTE on this computer.'}
            </p>
          )}
          {(folders.length > 0 || selected.folder) && (
            <div className="history-detail-folder">
              <label
                className="history-folder-label"
                htmlFor="saved-meeting-folder"
              >
                Folder
                <select
                  id="saved-meeting-folder"
                  className="history-folder-select"
                  value={selected.folder ?? ''}
                  disabled={busy}
                  onChange={(event) =>
                    void moveMeeting(selected.id, event.target.value || null)
                  }
                >
                  <option value="">Unfiled / Top</option>
                  {folders.map((folder) => (
                    <option key={folder} value={folder}>
                      {folder}
                    </option>
                  ))}
                </select>
              </label>
            </div>
          )}
          {memberSeries.length > 0 && (
            <div className="series-detail-links" aria-label="Linked series">
              {memberSeries.map((series) => (
                <button
                  key={series.id}
                  type="button"
                  className="secondary-button"
                  disabled={busy}
                  onClick={() => {
                    clearSelected();
                    setNoteReturnSeriesId(null);
                    setHighlightedNoteLine(null);
                    setActiveSeriesId(series.id);
                  }}
                >
                  <Link2 size={14} aria-hidden="true" />
                  Since last time: {series.name}
                </button>
              ))}
            </div>
          )}
          <CalendarSeriesOffer
            meetingId={selected.id}
            afterStop={false}
            live={deletionWaits}
            refreshKey={[
              refreshKey ?? 0,
              selected.revision,
              ...seriesList.map(
                (series) => `${series.id}:${series.meetingIds.length}`,
              ),
            ].join()}
            seriesButton={false}
            onOpenSeries={setActiveSeriesId}
            onChanged={() => void loadList()}
          />
        </header>

        {pickerOpen && (
          <MeetingSeriesPicker
            anchor={selected}
            meetings={listing?.meetings ?? []}
            existingSeries={seriesList}
            onRefresh={async () => {
              await loadList();
            }}
            onSaved={(saved) => {
              setPickerOpen(false);
              clearSelected();
              setNoteReturnSeriesId(null);
              setHighlightedNoteLine(null);
              setActiveSeriesId(saved.id);
              void loadList();
            }}
            onClose={() => {
              setPickerOpen(false);
              // Its dialog has closed, so the button can take the focus now.
              focusQuietly(linkButton.current);
            }}
          />
        )}

        <section
          className="history-section"
          aria-labelledby={`${id}-notes-heading`}
        >
          <h2 id={`${id}-notes-heading`}>Your notes</h2>
          {selected.notes.trim() ? (
            <pre className="history-text">
              {foundOwnNoteLine === undefined ? (
                selected.notes
              ) : (
                <>
                  {ownNoteLines
                    .slice(0, foundOwnNoteLine)
                    .map((line) => `${line}\n`)
                    .join('')}
                  <span
                    id="saved-own-note-line"
                    className="is-found-line"
                    tabIndex={-1}
                  >
                    {ownNoteLines[foundOwnNoteLine]}
                  </span>
                  {ownNoteLines
                    .slice(foundOwnNoteLine + 1)
                    .map((line) => `\n${line}`)
                    .join('')}
                </>
              )}
            </pre>
          ) : (
            <p className="history-help">No notes.</p>
          )}
        </section>

        {(selected.focus?.length ?? 0) > 0 && (
          <section
            className="history-section"
            aria-labelledby={`${id}-focus-heading`}
          >
            <h2 id={`${id}-focus-heading`}>Focus</h2>
            <ul className="history-focus">
              {selected.focus!.map((line, index) => (
                <li key={index}>{line}</li>
              ))}
            </ul>
          </section>
        )}

        <SavedMeetingNotes
          key={selected.id}
          meeting={selected}
          highlightedLine={
            highlightedNoteLine &&
            highlightedNoteLine.meetingId === selected.id &&
            highlightedNoteLine.revision === selected.revision
              ? highlightedNoteLine.lineNumber
              : foundNoteLine !== undefined
                ? foundNoteLine + 1
                : null
          }
          canCite={(time) =>
            selected.transcript.some((line) => clockTime(line.atMs) === time)
          }
          onCite={(time) => {
            const index = selected.transcript.findIndex(
              (line) => clockTime(line.atMs) === time,
            );
            focusTranscriptLine(index);
          }}
          sourceGeneration={openRequestRef.current}
          isCurrentSource={(generation) =>
            generation === openRequestRef.current
          }
          onUpdate={(updated, saved, generation) => {
            if (generation !== openRequestRef.current) return;
            setSelected((current) =>
              generation === openRequestRef.current &&
              current?.id === updated.id &&
              updated.revision >= current.revision
                ? updated
                : current,
            );
            setNotice(
              saved
                ? 'Meeting notes saved locally.'
                : 'Latest saved content loaded; your draft is kept.',
            );
            void loadList();
            if (saved)
              requestAnimationFrame(() =>
                document
                  .querySelector<HTMLElement>(
                    '.saved-meeting-notes:not(.saved-notes-regeneration) h2',
                  )
                  ?.focus(),
              );
          }}
        />

        <MeetingCommitmentsPanel
          key={`commitments-${selected.id}`}
          meeting={selected}
          onCiteTranscript={focusTranscriptLine}
          onJumpToNoteLine={(lineNumber) => {
            setSearchLine(null);
            setHighlightedNoteLine({
              meetingId: selected.id,
              revision: selected.revision,
              lineNumber,
              seq: Date.now(),
            });
            requestAnimationFrame(() => {
              const target = document.querySelector<HTMLElement>(
                `.saved-meeting-notes:not(.saved-notes-regeneration) [data-note-line="${lineNumber}"]`,
              );
              if (target) {
                target.scrollIntoView({ block: 'center' });
                target.focus({ preventScroll: true });
              }
            });
          }}
          onUpdated={(updated, announcement) => {
            setSelected((current) =>
              current?.id === updated.id && updated.revision >= current.revision
                ? updated
                : current,
            );
            setNotice(announcement);
            void loadList();
          }}
        />

        <SavedNotesRegeneration
          key={`regenerate-${selected.id}-${selected.revision}-${openRequestRef.current}`}
          meeting={selected}
          onCitation={focusTranscriptLine}
          onUpdate={(updated) => {
            setSelected((current) =>
              current?.id === updated.id &&
              current.revision === selected.revision
                ? updated
                : current,
            );
            setNotice('Reviewed regenerated notes saved locally.');
            requestAnimationFrame(() =>
              document
                .querySelector<HTMLElement>(
                  '.saved-meeting-notes:not(.saved-notes-regeneration) h2',
                )
                ?.focus(),
            );
            void loadList();
          }}
        />

        <section
          className="history-section"
          aria-labelledby={`${id}-cues-heading`}
        >
          <h2 id={`${id}-cues-heading`}>Cues shown ({selected.cues.length})</h2>
          {selected.cues.length === 0 ? (
            <p className="history-help">No cues shown.</p>
          ) : (
            <ul className="history-cues">
              {selected.cues.map((cue, index) => {
                const asked = cue.kind.trim().toLowerCase() === 'asked you';
                return (
                  <li
                    key={`${cue.atMs}-${index}`}
                    id={`saved-cue-${index}`}
                    tabIndex={-1}
                    className={`history-cue-item${asked ? ' is-asked' : ''}${foundAt('cue') === index ? ' is-found-line' : ''}`}
                  >
                    <div className="history-cue-head">
                      <span>
                        {asked && <span aria-hidden="true">@ </span>}
                        {cue.kind}
                      </span>
                      <time>{clockTime(cue.atMs)}</time>
                    </div>
                    <p className="history-cue-question">{cue.question}</p>
                    {cue.evidence.trim() && (
                      <p className="history-help">From: “{cue.evidence}”</p>
                    )}
                  </li>
                );
              })}
            </ul>
          )}
        </section>

        <SavedMeetingAsk
          meeting={selected}
          screensRemovedAt={screensRemovedAt}
          onCitation={focusTranscriptLine}
          onWriteNotes={() => {
            const section = document.querySelector<HTMLElement>(
              '.saved-notes-regeneration',
            );
            section?.scrollIntoView({ block: 'start' });
            section
              ?.querySelector<HTMLElement>('h2')
              ?.focus({ preventScroll: true });
          }}
        />

        {audioParts.length > 0 && (
          <MeetingAudioPlayer
            key={`audio-${selected.id}`}
            meetingId={selected.id}
            parts={audioParts}
            seek={audioSeek}
            onPlaybackChange={setAudioPlayback}
          />
        )}
        {audioNotices.length > 0 &&
          (audioParts.length > 0 ? (
            audioNotices
          ) : (
            <section
              className="history-section"
              aria-labelledby="missing-audio-heading"
            >
              <h2 id="missing-audio-heading">Audio</h2>
              {audioNotices}
            </section>
          ))}

        <SavedMarks
          key={`marks-${selected.id}`}
          meeting={selected}
          busy={busy}
          refreshKey={refreshKey}
          change={changeLineMark}
          reread={async () => {
            const { id } = selected;
            const generation = openRequestRef.current;
            try {
              const saved = await openKeptMeeting(id);
              if (generation !== openRequestRef.current) return null;
              setSelected((current) =>
                current?.id === id && saved.revision >= current.revision
                  ? saved
                  : current,
              );
              return saved;
            } catch {
              return null;
            }
          }}
          jump={focusTranscriptLine}
          canPlay={(atMs) => audioCoversMs(audioParts, atMs)}
          playing={audioPlayback.playing ? audioPlayback.activeTurnId : null}
          toggleAudio={(turnId, atMs, active) =>
            toggleTurnAudio(turnId, atMs, null, active)
          }
        />

        <SharedScreens
          key={`screens-${selected.id}`}
          screens={selected.screens ?? []}
          skipped={selected.screensSkipped}
          busy={busy}
          remove={removeScreens}
        />
        <ScreenStrip
          key={`pictures-${selected.id}`}
          screens={picturedScreens}
          pictures={pictures}
          open={openPicture}
        />
        <ScreenDialog
          key={`picture-${selected.id}`}
          meeting={selected.id}
          screens={picturedScreens}
          shown={shownPicture}
          pictures={pictures}
          busy={busy}
          show={setShownPicture}
          closed={leavePicture}
          remove={removeScreens}
        />

        {(() => {
          const originalIndices = new Map(
            selected.transcript.map((line, index) => [line, index]),
          );
          const spokenTranscript = selected.transcript.filter(
            (line) => !line.echo,
          );
          const echoCount =
            selected.transcript.length - spokenTranscript.length;
          // A cited or found echo is shown alone, without the others.
          const shownEcho =
            citedEcho ??
            (foundTranscriptLine === undefined
              ? undefined
              : selected.transcript[foundTranscriptLine]);
          const visibleTranscript = showEchoes
            ? selected.transcript
            : shownEcho?.echo
              ? selected.transcript.filter(
                  (line) => !line.echo || line === shownEcho,
                )
              : spokenTranscript;
          const hiddenCount =
            selected.transcript.length - visibleTranscript.length;
          // A resumed meeting is split where it was not transcribed.
          const gaps = selected.gaps ?? [];
          const cueCount = selected.cues.length;
          const cuesByPart = partitionCuesByGaps(selected.cues, gaps);
          const transcriptParts: (typeof visibleTranscript)[] = [];
          let rest = visibleTranscript;
          for (const gap of gaps) {
            const cut = rest.findIndex((line) => line.atMs >= gap.atMs);
            const at = cut === -1 ? rest.length : cut;
            transcriptParts.push(rest.slice(0, at));
            rest = rest.slice(at);
          }
          transcriptParts.push(rest);
          const heardSpeakers = selected.transcript.flatMap((line) =>
            line.speakerId !== undefined ? [line.speakerId] : [],
          );
          const groupedParts = transcriptParts.map((lines) =>
            groupTranscriptTurns(
              lines.map(
                (
                  line,
                ): GroupableLine & {
                  line: (typeof visibleTranscript)[number];
                } => ({
                  id: `saved-line-${originalIndices.get(line)}`,
                  atMs: line.atMs,
                  endMs: line.endMs,
                  text: line.text,
                  speaker: lineSpeaker(
                    line,
                    selected.speakerNames,
                    selected.speakerMerges,
                  ),
                  speakerId:
                    line.speakerId !== undefined
                      ? mergedSpeaker(line.speakerId, selected.speakerMerges)
                      : undefined,
                  source: line.label
                    ? line.label
                    : !both && line.speakerId === undefined
                      ? 'single'
                      : undefined,
                  isEcho: !!line.echo,
                  line,
                }),
              ),
            ),
          );
          const speakerOptions = collectSpeakerOptions(groupedParts.flat());
          const activeSpeakerKey = (() => {
            if (!speakerFilter) return null;
            if (speakerOptions.some((o) => o.key === speakerFilter)) {
              return speakerFilter;
            }
            if (speakerFilter.startsWith('id:')) {
              const rawId = Number(speakerFilter.slice(3));
              if (Number.isInteger(rawId)) {
                const resolvedKey = `id:${mergedSpeaker(rawId, selected.speakerMerges)}`;
                if (speakerOptions.some((o) => o.key === resolvedKey)) {
                  return resolvedKey;
                }
              }
            }
            return null;
          })();
          const filteredParts = groupedParts.map((partTurns) =>
            filterTranscriptTurns(partTurns, {
              query: transcriptQuery,
              speakerKey: activeSpeakerKey,
            }),
          );
          const totalMatchCount = filteredParts.reduce(
            (sum, part) => sum + part.matchCount,
            0,
          );
          const totalShownTurns = filteredParts.reduce(
            (sum, part) => sum + part.turns.length,
            0,
          );
          const hasTranscriptQuery = transcriptQuery.trim().length > 0;
          const hasTranscriptFilter =
            hasTranscriptQuery || activeSpeakerKey !== null;
          const filterStatus = formatTranscriptFilterStatus({
            query: transcriptQuery,
            speakerKey: activeSpeakerKey,
            matchCount: totalMatchCount,
            shownTurns: totalShownTurns,
          });
          const renderHighlightedText = (text: string) => {
            if (!hasTranscriptQuery) return text;
            return splitHighlightMatches(text, transcriptQuery).map(
              (part, index) =>
                part.match ? (
                  <mark key={index} className="transcript-search-match">
                    {part.text}
                  </mark>
                ) : (
                  <Fragment key={index}>{part.text}</Fragment>
                ),
            );
          };
          const renderTurns = (
            grouped: (typeof groupedParts)[number],
            filteredTurns: (typeof groupedParts)[number],
            partIndex: number,
          ) => {
            const partGapEndMs = gaps[partIndex]?.atMs ?? null;
            const originalTurnIndex = new Map(
              grouped.map((turn, idx) => [turn.id, idx]),
            );
            const partCues = showInlineCues
              ? (cuesByPart[partIndex] ?? [])
              : [];
            const entries = interleaveTranscriptCues(
              filteredTurns,
              partCues.map((entry) => entry.cue),
            );
            const rendered = entries.map((entry) => {
              if (entry.kind === 'cue') {
                const originalCueIndex =
                  partCues[entry.cueIndex]?.cueIndex ?? entry.cueIndex;
                return (
                  <TranscriptInlineCue
                    key={`inline-cue-${partIndex}-${originalCueIndex}`}
                    cue={entry.cue}
                  />
                );
              }
              const turn = entry.item;
              const turnIndex =
                originalTurnIndex.get(turn.id) ?? entry.itemIndex;
              if (turn.isEcho) {
                const { line } = turn.lines[0];
                return (
                  <article key={turn.id} className="transcript-segment is-echo">
                    <div className="transcript-segment-head">
                      {both && (
                        <strong>
                          {line.label === 'them' ? 'Them' : 'You'}
                        </strong>
                      )}
                      <span className="transcript-echo-label">Likely echo</span>
                      <time>{clockTime(line.atMs)}</time>
                    </div>
                    <p
                      id={`saved-transcript-${selected.id}-${selected.revision}-${turn.id}`}
                      tabIndex={-1}
                      className={
                        originalIndices.get(line) === foundTranscriptLine
                          ? 'transcript-line is-cited'
                          : undefined
                      }
                    >
                      {renderHighlightedText(line.text)}
                    </p>
                  </article>
                );
              }
              const displaySpeaker =
                turn.speakerId !== undefined
                  ? speakerLabel(
                      turn.speakerId,
                      selected.speakerNames,
                      selected.speakerMerges,
                    )
                  : turn.speaker;
              const mergeOptions =
                turn.speakerId !== undefined
                  ? speakerMergeOptions(
                      turn.speakerId,
                      heardSpeakers,
                      selected.speakerNames,
                      selected.speakerMerges,
                    )
                  : null;
              const nextSpokenTurn =
                grouped.slice(turnIndex + 1).find((c) => !c.isEcho) ?? null;
              const audioEnd = availableAudioEndMs(audioParts);
              const replay = turnReplay(
                turn,
                nextSpokenTurn ? nextSpokenTurn.startAtMs : null,
                audioEnd === null
                  ? null
                  : Math.min(audioEnd, partGapEndMs ?? audioEnd),
              );
              const endMs = replay.endMs;
              const timeLabel = formatTurnTime(
                turn.startAtMs,
                turn.spokenEndMs ?? turn.endAtMs,
              );
              const hasAudio = audioParts.length > 0;
              const isTurnToggleActive =
                hasAudio &&
                audioPlayback.playing &&
                audioPlayback.activeTurnId === turn.id;
              const continuousUpperMs = nextSpokenTurn
                ? nextSpokenTurn.startAtMs
                : partGapEndMs !== null
                  ? Math.min(partGapEndMs, endMs ?? partGapEndMs)
                  : (endMs ?? audioEnd ?? turn.endAtMs);
              const isTurnPlaying =
                hasAudio &&
                audioPlayback.playing &&
                (audioPlayback.activeTurnId !== null &&
                // Playing from a mark carries on, as Audio Play does.
                !audioPlayback.activeTurnId.startsWith('mark-')
                  ? audioPlayback.activeTurnId === turn.id ||
                    turn.lines.some(
                      ({ line }) =>
                        audioPlayback.activeTurnId ===
                        'excerpt-' + originalIndices.get(line),
                    )
                  : audioPlayback.positionMs >= turn.startAtMs &&
                    audioPlayback.positionMs < continuousUpperMs);
              return (
                <article
                  key={turn.id}
                  className={`transcript-segment${isTurnPlaying ? ' is-playing' : ''}`}
                >
                  <div className="transcript-segment-head">
                    {turn.speakerId !== undefined ? (
                      <SpeakerChip
                        speakerId={turn.speakerId}
                        label={displaySpeaker}
                        quickLabels={speakerQuickLabels(
                          selected.title,
                          displaySpeaker,
                        )}
                        disabled={busy}
                        isEditing={
                          editingSpeaker?.key === turn.id &&
                          editingSpeaker.speakerId === turn.speakerId
                        }
                        onStartEdit={() => {
                          setError('');
                          setEditingSpeaker({
                            key: turn.id,
                            speakerId: turn.speakerId!,
                          });
                        }}
                        onCancelEdit={() => setEditingSpeaker(null)}
                        onRename={submitSpeakerRename}
                        mergeTargets={mergeOptions?.targets}
                        joinedSpeakers={mergeOptions?.joined}
                        onMerge={submitSpeakerMerge}
                        onSplit={submitSpeakerSplit}
                      />
                    ) : (
                      both && (
                        <strong>{displaySpeaker || 'Unknown speaker'}</strong>
                      )
                    )}
                    {hasAudio ? (
                      <button
                        type="button"
                        className={`transcript-play-time${isTurnToggleActive ? ' is-playing' : ''}`}
                        disabled={endMs === null}
                        aria-label={
                          endMs === null
                            ? 'Bounded replay unavailable for ' + timeLabel
                            : (isTurnToggleActive ? 'Pause' : 'Play') +
                              ' ' +
                              timeLabel +
                              (replay.approximate ? ' (approximate)' : '')
                        }
                        title={
                          endMs === null
                            ? 'Turn end unavailable. Use Audio Play.'
                            : replay.approximate
                              ? 'Approximate replay boundary'
                              : undefined
                        }
                        onClick={() => {
                          if (endMs !== null)
                            toggleTurnAudio(
                              turn.id,
                              turn.startAtMs,
                              endMs,
                              isTurnToggleActive,
                            );
                        }}
                      >
                        <time>{timeLabel}</time>
                      </button>
                    ) : (
                      <time>{timeLabel}</time>
                    )}
                    {hasAudio && (endMs === null || replay.approximate) && (
                      <span className="muted">
                        {endMs === null
                          ? 'Replay unavailable · use Audio Play'
                          : 'Approximate'}
                      </span>
                    )}
                  </div>
                  <div className="transcript-turn-body">
                    {turn.paragraphs.map((paragraph, pIndex) => (
                      <p
                        key={paragraph[0].id}
                        className="transcript-paragraph"
                        data-paragraph-index={pIndex}
                      >
                        {paragraph.map(({ id: lineKey, line }, lIndex) => (
                          <Fragment key={lineKey}>
                            {lIndex > 0 ? ' ' : null}
                            <span
                              className={`transcript-line${originalIndices.get(line) === foundTranscriptLine ? ' is-cited' : ''}`}
                              id={`saved-transcript-${selected.id}-${selected.revision}-${lineKey}`}
                              tabIndex={-1}
                              data-at-ms={line.atMs}
                              title={clockTime(line.atMs)}
                            >
                              {renderHighlightedText(line.text)}
                            </span>
                          </Fragment>
                        ))}
                      </p>
                    ))}
                  </div>
                </article>
              );
            });
            // A search or a speaker shows its own lines, and no pictures.
            const from = partIndex ? gaps[partIndex - 1].atMs : 0;
            const inPart = hasTranscriptFilter
              ? []
              : picturedScreens.filter(
                  ({ atMs }) =>
                    atMs >= from && atMs < (partGapEndMs ?? Infinity),
                );
            if (!inPart.length) return rendered;
            // A cue stands with the line before it.
            let began = 0;
            const starts = entries.map((entry) => {
              if (entry.kind !== 'cue') began = entry.item.startAtMs;
              return began;
            });
            const places = placeScreens(starts, inPart);
            const small = (index: number) => {
              const here = places.get(index);
              return (
                here && (
                  <div className="transcript-screens" key={`at-${here[0].id}`}>
                    {here.map((screen) => (
                      <ScreenThumb
                        key={screen.id}
                        screen={screen}
                        pictures={pictures}
                        open={openPicture}
                        showTime
                      />
                    ))}
                  </div>
                )
              );
            };
            return [
              small(0),
              ...rendered.flatMap((node, index) => [node, small(index + 1)]),
            ];
          };
          const lineElement = (lineId: string) =>
            `saved-transcript-${selected.id}-${selected.revision}-${lineId}`;
          if (selecting?.id === selected.id)
            return (
              <section
                key="selecting"
                className="history-section"
                aria-label="Transcript"
                ref={transcriptSection}
                id="saved-meeting-transcript"
              >
                <SelectedLinesAsk
                  source={{
                    kind: 'saved',
                    id: selected.id,
                    revision: selected.revision,
                  }}
                  rows={selected.transcript.map((line, index) => ({
                    id: `saved-line-${index}`,
                    atMs: line.atMs,
                    text: line.text,
                    speaker:
                      both || line.speakerId !== undefined
                        ? lineSpeaker(
                            line,
                            selected.speakerNames,
                            selected.speakerMerges,
                          )
                        : '',
                    leftOut: line.echo ? 'echo' : undefined,
                    hidden: line.echo && !visibleTranscript.includes(line),
                  }))}
                  rowElement={lineElement}
                  place={selecting.place}
                  onClose={(leaving) => {
                    leavingLines.current = {
                      ...leaving,
                      line: leaving.line && lineElement(leaving.line),
                    };
                    setSelecting(null);
                  }}
                />
              </section>
            );
          return (
            <section
              className="history-section"
              aria-labelledby={`${id}-transcript-heading`}
              ref={transcriptSection}
              id="saved-meeting-transcript"
            >
              <div className="history-section-head">
                <h2 tabIndex={-1} id={`${id}-transcript-heading`}>
                  Transcript ({spokenTranscript.length})
                </h2>
                {selected.transcript.length > 0 && (
                  <div className="history-section-controls">
                    {spokenTranscript.length > 0 && (
                      <button
                        ref={selectLinesButton}
                        type="button"
                        className="text-button"
                        onClick={(event) => {
                          dropSecondPress(event.nativeEvent);
                          ++citationRequest.current;
                          setEditingSpeaker(null);
                          // A selection is an unbroken run, so it needs every line.
                          setTranscriptQuery('');
                          setSpeakerFilter(null);
                          setSelecting({
                            id: selected.id,
                            place: readPlace(
                              transcriptSection.current?.querySelectorAll(
                                '[id^="saved-transcript-"]',
                              ) ?? [],
                              null,
                            ),
                          });
                        }}
                      >
                        <ListChecks size={14} aria-hidden="true" />
                        Select lines
                      </button>
                    )}
                    {cueCount > 0 && (
                      <button
                        type="button"
                        className="transcript-cues-toggle"
                        aria-pressed={showInlineCues}
                        onClick={() => setShowInlineCues((open) => !open)}
                      >
                        Show cues ({cueCount})
                      </button>
                    )}
                    {echoCount > 0 && (
                      <button
                        type="button"
                        className="transcript-echo-toggle"
                        aria-expanded={hiddenCount === 0}
                        onClick={() => {
                          setCitedEcho(undefined);
                          setSearchLine(null);
                          ++citationRequest.current;
                          setShowEchoes(hiddenCount > 0);
                        }}
                      >
                        {hiddenCount === 0
                          ? `Hide ${echoCount} likely echo ${echoCount === 1 ? 'line' : 'lines'}`
                          : `Show ${hiddenCount} likely echo ${hiddenCount === 1 ? 'line' : 'lines'}`}
                      </button>
                    )}
                  </div>
                )}
              </div>
              <NameSpeakers
                key={selected.id}
                lines={selected.transcript}
                names={selected.speakerNames}
                merges={selected.speakerMerges}
                title={selected.title}
                busy={busy}
                rename={submitSpeakerRename}
                play={
                  audioParts.length
                    ? (line, label) => {
                        const index = spokenTranscript.indexOf(line);
                        const next = spokenTranscript[index + 1]?.atMs;
                        const gap = gaps.find((g) => g.atMs > line.atMs)?.atMs;
                        const limit = availableAudioEndMs(audioParts);
                        const bound = Math.min(
                          next ?? Infinity,
                          gap ?? Infinity,
                          limit ?? Infinity,
                        );
                        const replay = turnReplay(
                          {
                            startAtMs: line.atMs,
                            endAtMs: line.atMs,
                            spokenEndMs: line.endMs ?? null,
                          },
                          Number.isFinite(bound) ? bound : null,
                          limit,
                        );
                        const end = replay.endMs;
                        const key = 'excerpt-' + originalIndices.get(line);
                        const playing =
                          audioPlayback.playing &&
                          audioPlayback.activeTurnId === key;
                        const action = playing ? 'Pause' : 'Play';
                        return (
                          <button
                            type="button"
                            className="text-button"
                            disabled={end === null}
                            aria-label={
                              action +
                              ' excerpt for ' +
                              label +
                              (end === null
                                ? ' (unavailable)'
                                : replay.approximate
                                  ? ' (approximate)'
                                  : '')
                            }
                            onClick={() => {
                              if (end !== null)
                                toggleTurnAudio(key, line.atMs, end, playing);
                            }}
                          >
                            {action}
                          </button>
                        );
                      }
                    : undefined
                }
              />
              {visibleTranscript.length > 0 && (
                <div className="transcript-filter-bar">
                  <div className="transcript-search-row">
                    <div className="transcript-search">
                      <Search size={15} aria-hidden="true" />
                      <input
                        ref={transcriptSearchInput}
                        id={`${id}-transcript-search`}
                        type="search"
                        value={transcriptQuery}
                        placeholder="Find in transcript"
                        aria-label="Find in transcript"
                        onChange={(event) =>
                          setTranscriptQuery(event.target.value)
                        }
                        onKeyDown={(event) => {
                          if (event.key === 'Escape' && transcriptQuery) {
                            event.preventDefault();
                            event.stopPropagation();
                            setTranscriptQuery('');
                          }
                        }}
                      />
                      {transcriptQuery && (
                        <button
                          type="button"
                          className="icon-button transcript-search-clear"
                          aria-label="Clear transcript search"
                          onClick={() => {
                            setTranscriptQuery('');
                            transcriptSearchInput.current?.focus();
                          }}
                        >
                          <X size={14} aria-hidden="true" />
                        </button>
                      )}
                    </div>
                    {filterStatus && (
                      <span
                        className="transcript-search-count"
                        role="status"
                        aria-live="polite"
                      >
                        {filterStatus}
                      </span>
                    )}
                  </div>
                  {speakerOptions.length >= 2 && (
                    <div
                      className="transcript-speaker-filters"
                      role="group"
                      aria-label="Filter by speaker"
                    >
                      <button
                        type="button"
                        className="transcript-speaker-filter-btn"
                        aria-pressed={activeSpeakerKey === null}
                        onClick={() => setSpeakerFilter(null)}
                      >
                        All speakers
                      </button>
                      {speakerOptions.map((option) => (
                        <button
                          key={option.key}
                          type="button"
                          className="transcript-speaker-filter-btn"
                          aria-pressed={activeSpeakerKey === option.key}
                          onClick={() =>
                            setSpeakerFilter((current) =>
                              current === option.key ? null : option.key,
                            )
                          }
                        >
                          {option.label}
                        </button>
                      ))}
                    </div>
                  )}
                </div>
              )}
              {selected.transcript.length === 0 ? (
                <p className="history-help">No transcript lines.</p>
              ) : visibleTranscript.length === 0 ? null : hasTranscriptFilter &&
                totalShownTurns === 0 ? (
                <div className="transcript-filter-empty" role="status">
                  <p>No matching lines.</p>
                  <button
                    type="button"
                    className="secondary-button"
                    onClick={() => {
                      setTranscriptQuery('');
                      setSpeakerFilter(null);
                      requestAnimationFrame(() =>
                        transcriptSearchInput.current?.focus(),
                      );
                    }}
                  >
                    Clear filters
                  </button>
                </div>
              ) : (
                <div className="transcript">
                  {groupedParts.map((part, index) => {
                    const filteredPartTurns = filteredParts[index].turns;
                    if (hasTranscriptFilter && filteredPartTurns.length === 0) {
                      return null;
                    }
                    return (
                      <Fragment key={`part-${index}`}>
                        {index > 0 && (
                          <p className="transcript-gap" role="note">
                            {clockTime(gaps[index - 1].atMs)} ·{' '}
                            {gapText(gaps[index - 1])}
                          </p>
                        )}
                        {renderTurns(part, filteredPartTurns, index)}
                      </Fragment>
                    );
                  })}
                </div>
              )}
            </section>
          );
        })()}

        <details
          key={`diagnostics-${selected.id}`}
          className="history-diagnostics-disclosure"
        >
          <summary>Meeting diagnostics</summary>
          {keptMicrophoneLabel(selected.microphone) && (
            <p className="history-help history-microphone-backend">
              {keptMicrophoneLabel(selected.microphone)}
            </p>
          )}
          <SessionCueOutcomes
            value={selected.cueOutcomes}
            saved
            headingLevel={2}
          />
        </details>

        <dialog
          ref={exportDialog}
          className="export-dialog"
          onCancel={() => setExportPreview(null)}
          aria-labelledby={`${id}-export-title`}
        >
          <div className="dialog-heading">
            <h2 id={`${id}-export-title`}>Review your export</h2>
            <button
              type="button"
              className="icon-button"
              aria-label="Close export preview"
              onClick={(event) => {
                dropSecondPress(event.nativeEvent);
                setExportPreview(null);
              }}
            >
              <X size={20} />
            </button>
          </div>
          <p>The exact text that will be saved as Markdown.</p>
          {exportPreview !== null && (
            <ExportItemPicker
              cues={selected.cues}
              lines={buildKeptExportLines(selected)}
              selection={exportPicker}
              disabled={busy || exportUpdating}
              onChange={(next) => void updateExportSelection(next)}
            />
          )}
          <pre ref={exportPre} tabIndex={-1}>
            {exportPreview}
          </pre>
          {exportError && (
            <p role="alert" className="export-error">
              {exportError}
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
                setExportPreview(null);
              }}
            >
              Cancel
            </button>
            <button
              type="button"
              className="secondary-button"
              disabled={busy || exportUpdating || !exportPreview?.trim()}
              onClick={() => void copyExport()}
            >
              <Copy size={16} aria-hidden="true" />
              Copy Markdown
            </button>
            <button
              type="button"
              className="primary-button"
              disabled={busy}
              onClick={() => void saveExport()}
            >
              <ArrowDownToLine size={16} />
              Choose destination
            </button>
          </div>
        </dialog>
      </div>
    );
  }

  const archivedCount = (listing?.meetings ?? []).filter(
    (item) => item.archived,
  ).length;
  const filtered = notesOnly || !!fromDate || !!toDate;
  const activeFilterCount =
    (notesOnly ? 1 : 0) +
    (fromDate ? 1 : 0) +
    (toDate ? 1 : 0) +
    (showArchived ? 1 : 0);
  const clearAllFilters = () => {
    setFromDate('');
    setToDate('');
    setNotesOnly(false);
    setShowArchived(false);
  };
  const invalidDates = !!fromDate && !!toDate && fromDate > toDate;
  const visibleMeetings = (listing?.meetings ?? []).filter((item) => {
    const when = new Date(item.startedAtMs);
    const localDate = `${when.getFullYear()}-${String(when.getMonth() + 1).padStart(2, '0')}-${String(when.getDate()).padStart(2, '0')}`;
    return (
      !invalidDates &&
      (showArchived || !item.archived) &&
      (!notesOnly || item.hasNotes) &&
      (!fromDate || localDate >= fromDate) &&
      (!toDate || localDate <= toDate)
    );
  });
  const searching = query.trim().length > 0;
  const searchWords = listing?.searchWords ?? [];
  const foundIn = new Map(
    searching ? listing?.found?.map((found) => [found.id, found]) : [],
  );
  const withoutExcerpts =
    foundIn.size > 0 && visibleMeetings.some((item) => !foundIn.has(item.id));
  const canonicalFolder = new Map(folders.map((f) => [f.toLowerCase(), f]));
  const unfiledMeetings: KeptSummary[] = [];
  const meetingsByFolder = new Map<string, KeptSummary[]>(
    folders.map((folder) => [folder, []]),
  );
  for (const item of visibleMeetings) {
    const matched = item.folder
      ? canonicalFolder.get(item.folder.toLowerCase())
      : undefined;
    if (matched) {
      meetingsByFolder.get(matched)!.push(item);
    } else {
      unfiledMeetings.push(item);
    }
  }
  const visibleFolders =
    searching || filtered
      ? folders.filter(
          (folder) => (meetingsByFolder.get(folder)?.length ?? 0) > 0,
        )
      : folders;

  const renderMeetingRow = (item: KeptSummary) => {
    const folder = item.folder
      ? (canonicalFolder.get(item.folder.toLowerCase()) ?? null)
      : null;
    const siblings = folder ? meetingsByFolder.get(folder)! : unfiledMeetings;
    const index = siblings.findIndex((sibling) => sibling.id === item.id);
    const found = foundIn.get(item.id);
    const button = (
      <button
        ref={(node) => {
          if (node) meetingButtons.current.set(item.id, node);
          else meetingButtons.current.delete(item.id);
        }}
        type="button"
        className="history-item"
        disabled={busy}
        onClick={() => void openMeeting(item.id, undefined, {})}
      >
        <span className="history-item-title">{item.title}</span>
        <span className="history-meta">
          <span>{meetingDate(item.startedAtMs)}</span>
          <span>{minutes(item.durationMs)}</span>
          <span>{sourceNames[item.sources]}</span>
          {item.hasMeetingNotes && (
            <span className="history-tag">Meeting notes</span>
          )}
          {item.archived && <span className="history-tag">Archived</span>}
          {aiApps?.on && item.sharedWithAiApps && (
            <span className="history-tag">{AI_APPS_MARK}</span>
          )}
        </span>
      </button>
    );
    return (
      <li
        key={item.id}
        className={`history-row${item.archived ? ' is-archived' : ''}${dropTarget === item.id ? ' is-drop-target' : ''}`}
        onDragOver={(event) => {
          if (!busy && dragging && dragging !== item.id) {
            event.preventDefault();
            event.stopPropagation();
            event.dataTransfer.dropEffect = 'move';
            setDropTarget(item.id);
          }
        }}
        onDrop={(event) => dropMeeting(event, folder, item.id)}
      >
        {button}
        <div className="history-row-tools">
          <div
            className="history-order-controls"
            role="group"
            aria-label={`Organize ${item.title}`}
            // A touch screen has nothing to drag by here, so the hint names
            // what works there.
            title={touch ? ORGANIZE_BY_TOUCH : undefined}
            data-organizes={item.id}
          >
            {!touch && (
              <button
                type="button"
                className="icon-button history-drag-handle"
                aria-label={`Drag ${item.title}`}
                title={ORGANIZE_WITH_MOUSE}
                ref={(node) => {
                  if (node) dragHandles.current.set(item.id, node);
                  else dragHandles.current.delete(item.id);
                }}
                draggable={!busy}
                disabled={busy}
                onDragStart={(event) => {
                  event.dataTransfer.setData(
                    'application/x-talkqte-meeting-id',
                    item.id,
                  );
                  event.dataTransfer.effectAllowed = 'move';
                  setDragging(item.id);
                }}
                onDragEnd={() => {
                  setDragging(null);
                  setDropTarget(null);
                }}
              >
                <GripVertical size={15} aria-hidden="true" />
              </button>
            )}
            <button
              type="button"
              className="icon-button"
              aria-label={`Move ${item.title} up`}
              title="Move up"
              disabled={busy || index === 0}
              onClick={() =>
                void positionMeeting(
                  item.id,
                  folder,
                  siblings[index - 1].id,
                  'before',
                )
              }
            >
              <ArrowUp size={15} aria-hidden="true" />
            </button>
            <button
              type="button"
              className="icon-button"
              aria-label={`Move ${item.title} down`}
              title="Move down"
              disabled={busy || index === siblings.length - 1}
              onClick={() =>
                void positionMeeting(
                  item.id,
                  folder,
                  siblings[index + 1].id,
                  'after',
                )
              }
            >
              <ArrowDown size={15} aria-hidden="true" />
            </button>
          </div>
          {folders.length > 0 && (
            <select
              ref={(node) => {
                if (node) folderSelectors.current.set(item.id, node);
                else folderSelectors.current.delete(item.id);
              }}
              className="history-row-folder"
              aria-label={`Folder for ${item.title}`}
              value={item.folder ?? ''}
              disabled={busy}
              onChange={(event) =>
                void moveMeeting(item.id, event.target.value || null)
              }
            >
              <option value="">Unfiled / Top</option>
              {folders.map((folder) => (
                <option key={folder} value={folder}>
                  {folder}
                </option>
              ))}
            </select>
          )}
          <button
            type="button"
            className="text-button history-archive-button"
            aria-label={`${item.archived ? 'Unarchive' : 'Archive'} ${item.title}`}
            disabled={busy}
            onClick={() => void toggleArchived(item.id, !item.archived)}
          >
            {item.archived ? 'Unarchive' : 'Archive'}
          </button>
        </div>
        {found && (
          <MeetingSearchHits
            title={item.title}
            found={found}
            words={searchWords}
            disabled={busy}
            onOpen={(hit) =>
              void openMeeting(item.id, undefined, {
                result: { revision: found.revision, hit },
              })
            }
            inTray={(hit) => !!tray.find(item.id, found.revision, hit)}
            trayFull={(hit) =>
              trayFullAt === searchHitKey(item.id, hit.place) ? TRAY_FULL : ''
            }
            onTray={(hit, event) =>
              void toggleTray(item.id, found.revision, hit, event)
            }
            buttonRef={(place, node) => {
              const key = searchHitKey(item.id, place);
              if (node) hitButtons.current.set(key, node);
              else hitButtons.current.delete(key);
            }}
          />
        )}
      </li>
    );
  };

  return (
    <div className="history">
      <div className="history-page-head">
        <h1 ref={listHeading} tabIndex={-1}>
          Meetings
        </h1>
        <p className="page-description">
          Saved locally on {thisDevice(platform)}.
        </p>
      </div>

      <p className="visually-hidden" role="status">
        {notice}
      </p>

      {error && listing && <p role="alert">{error}</p>}

      {error && !listing ? (
        <div className="history-load-error" role="alert">
          <p>{error}</p>
          <div className="history-actions">
            <button
              type="button"
              className="secondary-button"
              disabled={loading}
              onClick={() => void loadList()}
            >
              {loading ? 'Retrying…' : 'Try again'}
            </button>
          </div>
        </div>
      ) : !desktop && listing?.availability !== 'on' ? (
        <p className="history-help">
          Meetings are available in the desktop app.
        </p>
      ) : listing?.availability === 'labRun' ? (
        <p className="history-help" role="status">
          Lab runs don’t read or save meetings.
        </p>
      ) : listing?.availability === 'unavailable' ? (
        <p className="history-help" role="status">
          Meetings are not available in this launch.
        </p>
      ) : listing?.availability === 'newer' ? (
        <p className="history-help" role="status">
          Your meetings were saved by a newer version of TalkQTE and are left as
          they are. Delete all meetings in Settings removes them.
        </p>
      ) : (
        <>
          <div
            className="history-view-tabs"
            role="tablist"
            aria-label="Meetings views"
            onKeyDown={(event) => {
              if (
                event.key !== 'ArrowLeft' &&
                event.key !== 'ArrowRight' &&
                event.key !== 'Home' &&
                event.key !== 'End'
              ) {
                return;
              }
              event.preventDefault();
              const next: 'meetings' | 'commitments' =
                event.key === 'Home'
                  ? 'meetings'
                  : event.key === 'End'
                    ? 'commitments'
                    : activeTab === 'meetings'
                      ? 'commitments'
                      : 'meetings';
              setActiveTab(next);
              requestAnimationFrame(() => {
                (next === 'meetings'
                  ? meetingsTabRef.current
                  : commitmentsTabRef.current
                )?.focus();
              });
            }}
          >
            <button
              ref={meetingsTabRef}
              type="button"
              role="tab"
              id={`${id}-tab-meetings`}
              className="history-view-tab"
              tabIndex={activeTab === 'meetings' ? 0 : -1}
              aria-selected={activeTab === 'meetings'}
              aria-controls={`${id}-panel-meetings`}
              onClick={() => setActiveTab('meetings')}
            >
              <span>All meetings</span>
            </button>
            <button
              ref={commitmentsTabRef}
              type="button"
              role="tab"
              id={`${id}-tab-commitments`}
              className="history-view-tab"
              tabIndex={activeTab === 'commitments' ? 0 : -1}
              aria-selected={activeTab === 'commitments'}
              aria-controls={`${id}-panel-commitments`}
              onClick={() => setActiveTab('commitments')}
            >
              <span>Commitments</span>
              {!!listing?.openCommitments && (
                <span className="history-view-tab-count">
                  {listing.openCommitments}
                </span>
              )}
            </button>
          </div>

          {activeTab === 'commitments' ? (
            <div
              role="tabpanel"
              id={`${id}-panel-commitments`}
              aria-labelledby={`${id}-tab-commitments`}
            >
              <CommitmentsView
                refreshKey={refreshKey}
                call={callChoice}
                onJumpToSource={(target: CommitmentJumpTarget, onRefused) => {
                  void openMeeting(target.meetingId, {
                    revision: target.revision,
                    lineNumber: target.lineNumber,
                    transcriptLineIndex: target.transcriptLineIndex,
                    fromCommitments: true,
                    onRefused,
                  });
                }}
                onChanged={() => {
                  void loadList();
                }}
              />
            </div>
          ) : (
            <div
              role="tabpanel"
              id={`${id}-panel-meetings`}
              aria-labelledby={`${id}-tab-meetings`}
              className="history"
            >
              <div className="history-controls">
                <div className="history-search">
                  <label className="visually-hidden" htmlFor={`${id}-search`}>
                    Search meetings
                  </label>
                  <Search size={16} aria-hidden="true" />
                  <input
                    ref={searchInput}
                    id={`${id}-search`}
                    type="search"
                    value={query}
                    maxLength={200}
                    placeholder="Search meetings…"
                    onChange={(event) => {
                      setQuery(event.target.value);
                      setSearchCollapsed({});
                    }}
                  />
                  {query && (
                    <button
                      type="button"
                      className="text-button history-clear-search"
                      onClick={() => {
                        setQuery('');
                        setSearchCollapsed({});
                      }}
                    >
                      Clear
                    </button>
                  )}
                </div>
                <button
                  ref={filtersButton}
                  type="button"
                  className={`secondary-button history-filters-btn${activeFilterCount > 0 ? ' has-active' : ''}`}
                  aria-expanded={filtersOpen || invalidDates}
                  aria-controls={`${id}-filters`}
                  onClick={() => setFiltersOpen((open) => !open)}
                >
                  <SlidersHorizontal size={14} aria-hidden="true" />
                  <span>
                    Filters
                    {activeFilterCount > 0 ? ` (${activeFilterCount})` : ''}
                  </span>
                </button>
                {!creatingFolder && (
                  <button
                    type="button"
                    ref={newFolderButton}
                    className="secondary-button history-new-folder-btn"
                    disabled={busy}
                    onClick={() => {
                      setError('');
                      setNotice('');
                      setRenamingFolder(null);
                      setConfirmDeleteFolder(null);
                      setNewFolderName('');
                      setCreatingFolder(true);
                    }}
                  >
                    <Plus size={15} aria-hidden="true" />
                    New folder
                  </button>
                )}
              </div>

              {activeFilterCount > 0 && !filtersOpen && !invalidDates && (
                <div
                  className="history-active-filters"
                  role="region"
                  aria-label="Active meeting filters"
                >
                  {fromDate && (
                    <span className="history-filter-chip">From {fromDate}</span>
                  )}
                  {toDate && (
                    <span className="history-filter-chip">To {toDate}</span>
                  )}
                  {notesOnly && (
                    <span className="history-filter-chip">Has notes</span>
                  )}
                  {showArchived && (
                    <span className="history-filter-chip">
                      Including archived
                    </span>
                  )}
                  <button
                    type="button"
                    className="text-button"
                    onClick={clearAllFilters}
                  >
                    Clear filters
                  </button>
                </div>
              )}

              {(tray.lines.length > 0 || tray.leftText) && (
                <LineTray
                  tray={tray}
                  checkKey={`${refreshKey ?? 0}:${listReads}`}
                  onOpen={(row, event) => {
                    if (busy) return;
                    dropSecondPress(event.nativeEvent);
                    void openMeeting(row.meetingId, undefined, {
                      tray: row,
                    }).then(settle);
                  }}
                  onTakeOff={(row, event) => {
                    // The next row takes this one's place and focus.
                    if (!meantForTray('take-off', event)) return;
                    tray.takeOff(row.key);
                    setNotice('Taken off the tray.');
                  }}
                  onEmpty={(event) => {
                    dropSecondPress(event.nativeEvent);
                    tray.empty();
                    setNotice('Tray emptied.');
                    searchInput.current?.focus();
                  }}
                  onDismiss={(event) => {
                    dropSecondPress(event.nativeEvent);
                    tray.dismissLeft();
                    (tray.lines.length
                      ? document.getElementById('line-tray-heading')
                      : searchInput.current
                    )?.focus();
                  }}
                  buttonRef={(key, node) => {
                    if (node) hitButtons.current.set(key, node);
                    else hitButtons.current.delete(key);
                  }}
                />
              )}

              {seriesList.length > 0 && (
                <section
                  className="series-list-section"
                  aria-labelledby={`${id}-series-heading`}
                >
                  <div className="series-list-head">
                    <h2 id={`${id}-series-heading`}>Since last time</h2>
                    <span className="history-help">
                      Linked meeting series ({seriesList.length})
                    </span>
                  </div>
                  <ul className="series-list">
                    {seriesList.map((series) => (
                      <li key={series.id}>
                        <button
                          type="button"
                          className="series-list-item"
                          disabled={busy}
                          onClick={() => {
                            setError('');
                            setNotice('');
                            setActiveSeriesId(series.id);
                          }}
                        >
                          <span className="series-list-name">
                            {series.name}
                          </span>
                          <span className="series-list-count">
                            {series.meetingIds.length} meetings
                          </span>
                        </button>
                      </li>
                    ))}
                  </ul>
                </section>
              )}

              {creatingFolder && (
                <form
                  className="history-folder-form"
                  onSubmit={(event) => {
                    event.preventDefault();
                    void submitCreateFolder();
                  }}
                >
                  <label className="history-field" htmlFor={`${id}-new-folder`}>
                    Folder name
                    <input
                      ref={newFolderInput}
                      id={`${id}-new-folder`}
                      type="text"
                      value={newFolderName}
                      maxLength={80}
                      placeholder="e.g. Client A"
                      disabled={busy}
                      onChange={(event) => setNewFolderName(event.target.value)}
                      onKeyDown={(event) => {
                        if (event.key === 'Escape') {
                          setCreatingFolder(false);
                          setNewFolderName('');
                          focusNewFolder();
                        }
                      }}
                    />
                  </label>
                  <div className="history-actions">
                    <button
                      type="submit"
                      className="primary-button"
                      disabled={busy || !newFolderName.trim()}
                    >
                      Create folder
                    </button>
                    <button
                      type="button"
                      className="secondary-button"
                      disabled={busy}
                      onClick={() => {
                        setCreatingFolder(false);
                        setNewFolderName('');
                        focusNewFolder();
                      }}
                    >
                      Cancel
                    </button>
                  </div>
                </form>
              )}
              {(filtersOpen || invalidDates) && (
                <div
                  id={`${id}-filters`}
                  className="history-filter-popover"
                  role="group"
                  aria-label="Filter meetings"
                  onKeyDown={(event) => {
                    if (event.key === 'Escape') {
                      event.stopPropagation();
                      setFiltersOpen(false);
                      filtersButton.current?.focus();
                    }
                  }}
                >
                  <div className="history-filter-row">
                    <label className="history-field">
                      From date
                      <input
                        type="date"
                        value={fromDate}
                        onChange={(event) => setFromDate(event.target.value)}
                      />
                    </label>
                    <label className="history-field">
                      To date
                      <input
                        type="date"
                        value={toDate}
                        onChange={(event) => setToDate(event.target.value)}
                      />
                    </label>
                    <label className="history-check">
                      <input
                        type="checkbox"
                        checked={notesOnly}
                        onChange={(event) => setNotesOnly(event.target.checked)}
                      />
                      Has notes
                    </label>
                    {(archivedCount > 0 || showArchived) && (
                      <label className="history-check">
                        <input
                          type="checkbox"
                          checked={showArchived}
                          onChange={(event) =>
                            setShowArchived(event.target.checked)
                          }
                        />
                        <span>Show archived ({archivedCount})</span>
                      </label>
                    )}
                    {activeFilterCount > 0 && (
                      <button
                        type="button"
                        className="secondary-button"
                        onClick={clearAllFilters}
                      >
                        Clear filters
                      </button>
                    )}
                  </div>
                </div>
              )}
              {invalidDates && (
                <p role="alert">From date must be on or before To date.</p>
              )}

              {listing && listing.unreadable > 0 && (
                <p className="history-help" role="status">
                  {listing.unreadable === 1
                    ? '1 meeting could not be read and was left untouched.'
                    : `${listing.unreadable} meetings could not be read and were left untouched.`}
                </p>
              )}

              <p className="visually-hidden" role="status">
                {searching && listing?.searchWords && visibleMeetings.length > 0
                  ? `${visibleMeetings.length} ${visibleMeetings.length === 1 ? 'meeting matches' : 'meetings match'}.`
                  : ''}
              </p>

              {withoutExcerpts && (
                <p className="history-help">
                  Excerpts are shown for the first {foundIn.size} matching
                  meetings. Add a word to narrow the search.
                </p>
              )}

              {listing &&
              visibleMeetings.length === 0 &&
              (searching || filtered || folders.length === 0) ? (
                <div className="history-empty">
                  {filtered ? (
                    <>
                      <p>
                        No meetings match these filters
                        {searching ? ' and search' : ''}.
                      </p>
                      <button
                        type="button"
                        className="secondary-button"
                        onClick={() => {
                          setFromDate('');
                          setToDate('');
                          setNotesOnly(false);
                        }}
                      >
                        Clear filters
                      </button>
                    </>
                  ) : searching ? (
                    <>
                      <p>No meetings match “{query.trim()}”.</p>
                      <button
                        type="button"
                        className="secondary-button"
                        onClick={() => setQuery('')}
                      >
                        Clear search
                      </button>
                    </>
                  ) : archivedCount > 0 && !showArchived ? (
                    <>
                      <p>
                        {archivedCount === 1
                          ? '1 archived meeting is hidden from the list and from auto prior context.'
                          : `${archivedCount} archived meetings are hidden from the list and from auto prior context.`}
                      </p>
                      <button
                        type="button"
                        className="secondary-button"
                        onClick={() => setShowArchived(true)}
                      >
                        Show archived
                      </button>
                    </>
                  ) : (
                    <p>
                      {afterKeep === 'ask'
                        ? 'No meetings yet. Choose Keep meeting after a session ends to save one here.'
                        : afterKeep === 'off'
                          ? 'No meetings yet. Auto-save is off in Settings.'
                          : 'No meetings yet. Ended sessions save here automatically.'}
                    </p>
                  )}
                </div>
              ) : (
                <>
                  <section
                    className={`history-unfiled${dropTarget === 'unfiled' ? ' is-drop-target' : ''}`}
                    aria-label="Unfiled meetings"
                    onDragOver={(event) => {
                      if (!busy && dragging) {
                        event.preventDefault();
                        event.dataTransfer.dropEffect = 'move';
                        setDropTarget('unfiled');
                      }
                    }}
                    onDrop={(event) => dropMeeting(event, null)}
                  >
                    <h2 className="history-group-title">Unfiled</h2>
                    {unfiledMeetings.length > 0 ? (
                      <ul className="history-list" aria-label="Meetings">
                        {unfiledMeetings.map(renderMeetingRow)}
                      </ul>
                    ) : (
                      <p className="history-help">
                        Drop a meeting here to move it out of a folder.
                      </p>
                    )}
                  </section>

                  {visibleFolders.map((folder) => {
                    const folderMeetings = meetingsByFolder.get(folder) ?? [];
                    const isEditingFolder =
                      renamingFolder === folder ||
                      confirmDeleteFolder === folder;
                    const isOpen = isEditingFolder
                      ? true
                      : searching || filtered
                        ? !(
                            Object.hasOwn(searchCollapsed, folder) &&
                            searchCollapsed[folder]
                          )
                        : !(
                            Object.hasOwn(collapsedFolders, folder) &&
                            collapsedFolders[folder]
                          );
                    const countWord =
                      folderMeetings.length === 1 ? 'meeting' : 'meetings';
                    return (
                      <div
                        key={folder}
                        className={`history-folder-group${dropTarget === `folder:${folder}` ? ' is-drop-target' : ''}`}
                        onDragOver={(event) => {
                          if (!busy && dragging) {
                            event.preventDefault();
                            event.dataTransfer.dropEffect = 'move';
                            setDropTarget(`folder:${folder}`);
                          }
                        }}
                        onDrop={(event) => dropMeeting(event, folder)}
                      >
                        <details className="history-folder" open={isOpen}>
                          <summary
                            ref={(node) => {
                              if (node) folderHeaders.current.set(folder, node);
                              else folderHeaders.current.delete(folder);
                            }}
                            className="history-folder-summary"
                            onClick={(event) => {
                              event.preventDefault();
                              if (isEditingFolder) return;
                              if (searching || filtered) {
                                setSearchCollapsed((prev) => ({
                                  ...prev,
                                  [folder]: isOpen,
                                }));
                              } else {
                                setCollapsedFolders((prev) => ({
                                  ...prev,
                                  [folder]: isOpen,
                                }));
                              }
                            }}
                          >
                            <ChevronRight
                              size={16}
                              className="history-folder-chevron"
                              aria-hidden="true"
                            />
                            <span className="history-folder-name">
                              {folder}
                            </span>
                            <span
                              className="history-folder-sep"
                              aria-hidden="true"
                            >
                              ·
                            </span>
                            <span className="history-folder-count">
                              {folderMeetings.length}
                            </span>
                            <span className="visually-hidden">
                              {' '}
                              {countWord}
                            </span>
                          </summary>
                          <div className="history-folder-body">
                            {renamingFolder === folder && (
                              <form
                                className="history-folder-form"
                                onSubmit={(event) => {
                                  event.preventDefault();
                                  void submitRenameFolder();
                                }}
                              >
                                <label
                                  className="history-field"
                                  htmlFor={`${id}-rename-folder`}
                                >
                                  Folder name
                                  <input
                                    ref={renameFolderInput}
                                    id={`${id}-rename-folder`}
                                    type="text"
                                    value={draftFolderName}
                                    maxLength={80}
                                    disabled={busy}
                                    onChange={(event) =>
                                      setDraftFolderName(event.target.value)
                                    }
                                    onKeyDown={(event) => {
                                      if (event.key === 'Escape') {
                                        setRenamingFolder(null);
                                        setDraftFolderName('');
                                        focusFolder(folder);
                                      }
                                    }}
                                  />
                                </label>
                                <div className="history-actions">
                                  <button
                                    type="submit"
                                    className="primary-button"
                                    disabled={busy || !draftFolderName.trim()}
                                  >
                                    Save folder
                                  </button>
                                  <button
                                    type="button"
                                    className="secondary-button"
                                    disabled={busy}
                                    onClick={() => {
                                      setRenamingFolder(null);
                                      setDraftFolderName('');
                                      focusFolder(folder);
                                    }}
                                  >
                                    Cancel
                                  </button>
                                </div>
                              </form>
                            )}

                            {confirmDeleteFolder === folder && (
                              <div
                                ref={confirmDeleteFolderBox}
                                tabIndex={-1}
                                className="history-confirm"
                                role="group"
                                aria-labelledby={`${id}-delete-folder-title`}
                                onKeyDown={(event) => {
                                  if (event.key === 'Escape' && !busy) {
                                    event.preventDefault();
                                    setConfirmDeleteFolder(null);
                                    focusFolder(folder);
                                  }
                                }}
                              >
                                <p id={`${id}-delete-folder-title`}>
                                  Delete folder “{folder}”? Any meetings in this
                                  folder will move to unfiled at the top (none
                                  will be deleted).
                                </p>
                                <div className="history-actions">
                                  <button
                                    type="button"
                                    className="secondary-button history-danger"
                                    disabled={busy}
                                    onClick={() => void submitDeleteFolder()}
                                  >
                                    Delete folder
                                  </button>
                                  <button
                                    type="button"
                                    className="secondary-button"
                                    disabled={busy}
                                    onClick={() => {
                                      setConfirmDeleteFolder(null);
                                      focusFolder(folder);
                                    }}
                                  >
                                    Cancel
                                  </button>
                                </div>
                              </div>
                            )}

                            {folderMeetings.length === 0 ? (
                              <p className="history-help">
                                No meetings in this folder yet.
                              </p>
                            ) : (
                              <ul
                                className="history-list"
                                aria-label={`Meetings in ${folder}`}
                              >
                                {folderMeetings.map(renderMeetingRow)}
                              </ul>
                            )}
                          </div>
                        </details>
                        <div className="history-folder-actions">
                          <button
                            type="button"
                            className="icon-button"
                            aria-label={`Rename folder ${folder}`}
                            title="Rename folder"
                            disabled={busy}
                            onClick={() => {
                              setError('');
                              setNotice('');
                              setCreatingFolder(false);
                              setConfirmDeleteFolder(null);
                              setDraftFolderName(folder);
                              setRenamingFolder(folder);
                            }}
                          >
                            <Pencil size={15} aria-hidden="true" />
                          </button>
                          <button
                            type="button"
                            className="icon-button history-danger-icon"
                            aria-label={`Delete folder ${folder}`}
                            title="Delete folder"
                            disabled={busy}
                            onClick={() => {
                              setError('');
                              setNotice('');
                              setCreatingFolder(false);
                              setRenamingFolder(null);
                              setConfirmDeleteFolder(folder);
                            }}
                          >
                            <Trash2 size={15} aria-hidden="true" />
                          </button>
                        </div>
                      </div>
                    );
                  })}
                </>
              )}

              {loading && !listing && (
                <p className="history-help" role="status">
                  Loading meetings…
                </p>
              )}
            </div>
          )}
        </>
      )}
    </div>
  );
}
