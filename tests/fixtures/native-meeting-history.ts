// Fictional kept meetings for browser tests: an in-memory stand-in for the
// Rust history commands. It writes nothing; storage, permissions, versions
// and bounds are tested in Rust.
import { currentPreferences } from './native-provider-keys';
import * as preparedFixture from './native-prepared-meetings';
import * as screens from './native-screens';
import { emit } from '@tauri-apps/api/event';
import {
  clockTime,
  type ContextItem,
  type EndPrompt,
  type EndPromptAction,
  type ExportSelection,
  type PickedNotes,
  type Snapshot,
} from '../../src/lib/types';
import {
  previewMergeSpeakers,
  speakerLabel as resolveSpeakerLabel,
} from '../../src/lib/speakerMerges';
import fictionalTone from './audio/fictional-tone.aac?url';
import openMeetingEvent from './open-meeting-event.json';
import type {
  AfterSessionKeep,
  AudioPart,
  CommitmentCorrection,
  CommitmentFilter,
  CommitmentId,
  CommitmentRecord,
  CommitmentsListing,
  CommitmentSourceRef,
  CommitmentStatus,
  CommitmentUndo,
  ConfirmCommitmentInput,
  ConfirmedCommitment,
  KeepLineCommitmentInput,
  HistoryAvailability,
  FoundInMeeting,
  KeptListing,
  KeptMeeting,
  KeptSummary,
  LooseEndCitation,
  LooseEndItem,
  LooseEndSection,
  MeetingRef,
  MeetingSeries,
  NextCallChoice,
  NextCallCleared,
  NextCallGone,
  NextCallListing,
  NextCallRow,
  SeriesLooseEnds,
  SeriesMeetingEntry,
  SearchHit,
  SearchPlace,
  SeriesReadProvenance,
  UpdateCommitmentInput,
} from '../../src/lib/meetingHistory';

// Keep as a local literal so this fixture never value-imports src/lib/bridge.ts
// before mockIPC installs window.__TAURI_INTERNALS__.
const SOURCE_UNVERIFIED_AFTER_DELETION_MESSAGE =
  'A source could not be verified after deletion. Open the series again.';

function defaultTitle(startedAtMs: number): string {
  const when = new Date(startedAtMs);
  if (Number.isNaN(when.getTime())) return 'Saved meeting';
  const date = when.toLocaleDateString(undefined, {
    day: 'numeric',
    month: 'short',
    year: 'numeric',
  });
  const time = when.toLocaleTimeString(undefined, {
    hour: '2-digit',
    minute: '2-digit',
  });
  return `Meeting, ${date}, ${time}`;
}

export const commands = [
  'meeting_history_status',
  'set_after_session_keep',
  'set_auto_prior_context',
  'keep_meeting_in_history',
  'update_kept_session_meeting',
  'answer_recovery',
  'kept_meeting_audio_parts',
  'kept_meeting_audio',
  'kept_meeting_missing_audio',
  'kept_meetings',
  'open_kept_meeting',
  'rename_kept_meeting',
  'rename_kept_meeting_speaker',
  'merge_kept_meeting_speaker',
  'unmerge_kept_meeting_speaker',
  'edit_kept_meeting_notes',
  'set_kept_line_mark',
  'remove_kept_screens',
  'kept_screen_picture',
  'save_kept_screen_picture',
  'saved_notes_plan',
  'write_saved_notes',
  'cancel_saved_notes',
  'replace_saved_notes',
  'set_kept_meeting_archived',
  'set_kept_meeting_shared_with_ai_apps',
  'meetings_for_ai_apps_status',
  'set_meetings_for_ai_apps',
  'delete_kept_meeting',
  'delete_all_kept_meetings',
  'create_meeting_folder',
  'rename_meeting_folder',
  'delete_meeting_folder',
  'set_kept_meeting_folder',
  'position_kept_meeting',
  'kept_meeting_export_preview',
  'export_kept_meeting',
  'list_meeting_series',
  'create_meeting_series',
  'add_meetings_to_series',
  'unlink_meeting_from_series',
  'read_meeting_series_loose_ends',
  'add_series_change',
  'remove_series_change',
  'verify_meeting_series_sources',
  'confirm_meeting_commitment',
  'keep_line_commitment',
  'update_meeting_commitment',
  'remove_meeting_commitment',
  'undo_remove_meeting_commitment',
  'list_meeting_commitments',
  'set_next_call_choice',
  'clear_next_call',
  'list_next_call',
];

const preloaded = window as typeof window & {
  standInHoldNextCall?: boolean;
  standInMeetings?: (Omit<KeptMeeting, 'id' | 'revision'> & {
    id?: string;
    revision?: number;
  })[];
  standInRecovery?: Omit<KeptMeeting, 'id' | 'revision'>;
  /** Fictional audio parts, by meeting title. */
  standInAudio?: Record<string, AudioPart[]>;
  /** Where recorded audio was lost, by meeting title. */
  standInMissingAudio?: Record<string, number[]>;
  standInWaitingAudio?: Record<string, number[]>;
  standInAutoPriorContext?: boolean;
  /** Whether meetings can be saved in this fictional launch. */
  standInAvailability?: HistoryAvailability;
  /** Series that are there at launch, by their meetings' titles. */
  standInSeries?: { name: string; titles: string[] }[];
  /** Marked lines kept as commitments before launch. */
  standInLineCommitments?: { title: string; index: number; owner: string }[];
};

/** Every command the notebook invoked, with its arguments. */
export const calls: { command: string; args: unknown }[] = [];
let availability: HistoryAvailability = preloaded.standInAvailability ?? 'on';
/** An unsaved fictional meeting offered for recovery, as found at launch. */
let offerId = 0;
const deletedDuringRecovery = location.search.includes(
  'delete-during-recovery',
);
/** Unsaved meetings behind the first one: `&waiting-recoveries=2`. */
let waitingRecoveries = Number(
  new URLSearchParams(location.search).get('waiting-recoveries') ?? 0,
);
const retryRecovery = location.search.includes('retry-recovery');
let recovery: Omit<KeptMeeting, 'id' | 'revision'> | null =
  preloaded.standInRecovery ?? null;
let afterSessionKeep: AfterSessionKeep = 'auto';
let autoPriorContext: boolean = preloaded.standInAutoPriorContext ?? true;
let meetings: KeptMeeting[] = [];
/** A commitment made from a marked line, as the meeting's file holds it:
 * apart from what `open_kept_meeting` returns. The real file holds a
 * fingerprint of the words; this stand-in is not a file and holds them. */
interface LineCommitment {
  id: string;
  atMs: number;
  line: number;
  words: string;
  correction: CommitmentCorrection;
  status: CommitmentStatus;
  madeAtMs: number;
  updatedAtMs: number;
}
const lineCommitments = new Map<string, LineCommitment[]>();
const linesKept = (meeting: KeptMeeting) =>
  lineCommitments.get(meeting.id) ?? [];
/** The last commitment removed, as Rust holds it in memory for Undo: the
 * record itself and its place. A reload is a new launch and holds none. */
let removedCommitment:
  | ({ id: CommitmentId; at: number } & (
      { note: ConfirmedCommitment } | { line: LineCommitment }
    ))
  | null = null;
/** The next call of this command waits until released. */
let holdWrite: string | null = null;
let releaseWrite: (() => void) | undefined;
let holdKeep = false;
let releaseKeep: (() => void) | undefined;
let nextKeepFailure: string | null = null;
let folders: string[] = [];
let seriesList: MeetingSeries[] = [];
let deletionCounter = 0;
let next = 0;
let nextSeries = 0;
/** Stands in for the pairs in Rust's index. The words here play the part of
 * its fingerprint: they find a line again and are never shown from here. */
let pairs: {
  id: string;
  seriesId: string;
  sides: {
    meetingId: string;
    section: LooseEndSection;
    lineNumber: number;
    words: string;
  }[];
}[] = [];
let nextPair = 0;
let nextPairFailure: string | null = null;
function failPair() {
  const message = nextPairFailure;
  nextPairFailure = null;
  if (message) throw message;
}
function dropUnlinkedPairs() {
  pairs = pairs.filter(({ seriesId, sides }) => {
    const series = seriesList.find(({ id }) => id === seriesId);
    return sides.every(({ meetingId }) =>
      series?.meetingIds.includes(meetingId),
    );
  });
}
/** Stands in for `nextCall` in Rust's index: what the person ticked to bring
 * to their next call, as IDs and numbers and nothing else. It is the one
 * thing here that outlives a reload, as the index outlives a quit: it is
 * kept in this tab's session storage, where a test can read exactly what
 * was written. */
type StoredChoice =
  | {
      kind: 'question';
      seriesId: string;
      meetingId: string;
      notesRevision: number;
      lineNumber: number;
    }
  | {
      kind: 'commitment';
      meetingId: string;
      notesRevision: number;
      actionId: string;
      seriesId?: string;
    };
const NEXT_CALL_STORE = 'standInNextCall';
const MAX_NEXT_CALL = 50;
let nextCall: StoredChoice[] = [];
function writeNextCall() {
  if (nextCall.length)
    sessionStorage.setItem(NEXT_CALL_STORE, JSON.stringify(nextCall));
  else sessionStorage.removeItem(NEXT_CALL_STORE);
}
/** As every Rust read does: a choice goes when its meeting is not listed or
 * the series it was ticked under no longer holds it. */
function pruneNextCall() {
  const kept = nextCall.filter(
    (choice) =>
      meetings.some(({ id }) => id === choice.meetingId) &&
      (!choice.seriesId ||
        seriesList
          .find(({ id }) => id === choice.seriesId)
          ?.meetingIds.includes(choice.meetingId)),
  );
  if (kept.length !== nextCall.length) {
    nextCall = kept;
    writeNextCall();
  }
}
/** Meetings whose file is there and cannot be read, by ID. */
const unreadableMeetings = new Set<string>();
// Set before launch for a first read of the rows that is slow.
let holdNextCallRead: boolean | 'late' = false;
// Every read waits, from launch if set before it.
let holdNextCallReads = !!preloaded.standInHoldNextCall;
let releaseNextCallRead: (() => void) | undefined;
/** `clear_next_call` waits, or fails, until told otherwise. */
let holdClears = false;
let releaseClears: (() => void) | undefined;
let failClears = false;
let failNextChoice: string | null = null;
let holdChoice: boolean | 'answer' = false;
let releaseChoice: (() => void) | undefined;
const NO_GONE: NextCallGone = {
  notesChanged: 0,
  lineChanged: 0,
  closed: 0,
  removed: 0,
  unavailable: 0,
};
let nextAction = 0;
let autoContextItems: ContextItem[] = [];
const manualContextItems = new Map<string, ContextItem>();
const dismissedAutoIds = new Set<string>();

for (const item of preloaded.standInMeetings ?? []) {
  const id = item.id ?? (++next).toString(16).padStart(32, '0');
  const revision = item.revision ?? 1;
  meetings.push({ ...item, id, revision });
  if (item.folder && !folders.includes(item.folder)) folders.push(item.folder);
}
for (const { name, titles } of preloaded.standInSeries ?? [])
  seriesList.push({
    id: `s${(++nextSeries).toString(16).padStart(31, '0')}`,
    name,
    meetingIds: titles.map(
      (title) => meetings.find((item) => item.title === title)!.id,
    ),
  });
// What an earlier load of this tab stored, as the index is there after a
// quit. Read leniently, as Rust reads it. `pruneNextCall` runs once the
// commitments made from lines are in place, at the end of this file.
try {
  const kept: unknown = JSON.parse(
    sessionStorage.getItem(NEXT_CALL_STORE) ?? '[]',
  );
  if (Array.isArray(kept)) nextCall = kept as StoredChoice[];
} catch {
  nextCall = [];
}

const AUTO_STOP_WORDS = new Set([
  'about',
  'after',
  'again',
  'agenda',
  'ahead',
  'all',
  'and',
  'any',
  'are',
  'but',
  'call',
  'can',
  'catch',
  'check',
  'could',
  'daily',
  'discussion',
  'every',
  'first',
  'for',
  'from',
  'going',
  'has',
  'have',
  'into',
  'live',
  'meeting',
  'minutes',
  'month',
  'monthly',
  'not',
  'notes',
  'other',
  'our',
  'people',
  'planning',
  'quick',
  'really',
  'review',
  'session',
  'should',
  'standup',
  'still',
  'sync',
  'talkqte',
  'team',
  'that',
  'the',
  'their',
  'there',
  'these',
  'thing',
  'things',
  'think',
  'this',
  'those',
  'today',
  'tomorrow',
  'update',
  'was',
  'weekly',
  'were',
  'where',
  'which',
  'while',
  'will',
  'with',
  'would',
  'yesterday',
  'your',
]);

function contextTokens(text: string): string[] {
  const tokens: string[] = [];
  for (const raw of text.split(/[^\p{L}\p{N}']+/u)) {
    const word = raw.replace(/^'+|'+$/g, '').toLowerCase();
    if (
      word.length >= 3 &&
      /\p{L}/u.test(word) &&
      !AUTO_STOP_WORDS.has(word) &&
      !tokens.includes(word)
    ) {
      tokens.push(word);
    }
  }
  return tokens;
}

export function refreshAutoContext(
  focus: string[],
  sessionTitle: string | null,
  status: Snapshot['status'],
  live: boolean,
): boolean {
  if (availability !== 'on') {
    if (autoContextItems.length === 0) return false;
    autoContextItems = [];
    return true;
  }
  if (!autoPriorContext) {
    if (autoContextItems.length === 0) return false;
    autoContextItems = [];
    return true;
  }
  if (status !== 'ready' || live) return false;

  const keywords: string[] = [];
  for (const line of focus) {
    for (const token of contextTokens(line)) {
      if (!keywords.includes(token)) keywords.push(token);
    }
  }
  if (sessionTitle) {
    for (const token of contextTokens(sessionTitle)) {
      if (!keywords.includes(token)) keywords.push(token);
    }
  }

  const candidates: {
    item: ContextItem;
    startedAtMs: number;
    matched: number;
    titleMatched: number;
  }[] = [];
  for (const meeting of meetings) {
    if (meeting.archived) continue;
    if (dismissedAutoIds.has(meeting.id)) continue;
    if (manualContextItems.has(meeting.id)) continue;
    const item = toContextItem(meeting);
    if (!item) continue;
    let matched = 0;
    let titleMatched = 0;
    if (keywords.length > 0) {
      const titleTokens = contextTokens(item.title);
      const noteTokens = contextTokens(item.excerpt);
      for (const kw of keywords) {
        const inTitle = titleTokens.includes(kw);
        const inNotes = noteTokens.includes(kw);
        if (inTitle) titleMatched++;
        if (inTitle || inNotes) matched++;
      }
    }
    candidates.push({
      item: { ...item, autoSelected: true },
      startedAtMs: meeting.startedAtMs,
      matched,
      titleMatched,
    });
  }
  candidates.sort(
    (a, b) =>
      b.matched - a.matched ||
      b.titleMatched - a.titleMatched ||
      b.startedAtMs - a.startedAtMs ||
      a.item.sourceId.localeCompare(b.item.sourceId),
  );
  const nextAuto = candidates.slice(0, 3).map((c) => c.item);
  if (JSON.stringify(nextAuto) === JSON.stringify(autoContextItems)) {
    return false;
  }
  autoContextItems = nextAuto;
  return true;
}

if ((preloaded.standInMeetings ?? []).length > 0 && autoPriorContext) {
  refreshAutoContext([], null, 'ready', false);
}

export function selectedContextItems(): ContextItem[] {
  return structuredClone([...manualContextItems.values(), ...autoContextItems]);
}

export function removeHistoryContextItem(sourceId: string) {
  const id = sourceId.trim();
  manualContextItems.delete(id);
  autoContextItems = autoContextItems.filter((item) => item.sourceId !== id);
  dismissedAutoIds.add(id);
}

export function removeAllHistoryContext(): number {
  const count = manualContextItems.size + autoContextItems.length;
  for (const id of manualContextItems.keys()) dismissedAutoIds.add(id);
  for (const item of autoContextItems) dismissedAutoIds.add(item.sourceId);
  manualContextItems.clear();
  autoContextItems = [];
  return count;
}
// Model topic text as well as notes for the ended notebook's changed flag.
// Rust compares all kept content, including the list but not its display phase.
function topicText(snapshot: Snapshot) {
  return JSON.stringify(
    snapshot.liveList?.items
      .filter((item) => item.section === 'topic')
      .map((item) => item.text) ?? [],
  );
}

/** The session the last keep came from, and what it held then. */
let sessionKept: {
  id: string;
  notes: string;
  focus: string[];
  topics: string;
  session: number;
  audioSaveError?: string;
} | null = null;
let audioAttachFails = location.search.includes('audio-attach-failed');
/** Meetings whose own session could not attach its audio. */
const audioAttachWaits = location.search.includes('audio-attach-waits');
const lostSessionAudio = new Set<string>();
const waitingSessionAudio = new Set<string>();
let endPrompt: (EndPrompt & { keptId: string | null }) | null = null;
let failNext: string | null = null;
/** Meetings for AI apps, as the fictional settings file holds it. */
const aiApps: {
  on: boolean;
  fixed?: 'labRun' | 'newerSettings' | 'noFolder';
  executable?: string;
  /** The status cannot be read: Rust answers with a refusal. */
  unreadable?: boolean;
} = {
  on: false,
  executable: '/Applications/TalkQTE.app/Contents/MacOS/talkqte',
};
const aiAppsStatus = () => ({
  on: aiApps.on,
  canChange: !aiApps.fixed,
  ...(aiApps.fixed ? { fixed: aiApps.fixed } : {}),
  ...(aiApps.executable ? { executable: aiApps.executable } : {}),
});
/** How Rust reports an ended session that is not saved. */
let unsaved: { copyWaits?: boolean; updatesSaved?: boolean } = {};
let nextPositionFailure: string | null = null;
let holdVerification = false;
let releaseVerification: (() => void) | undefined;
let holdOpen = false;
// The held read answers with the meeting as it is when released.
let holdOpenLate = false;
let releaseOpen: (() => void) | null = null;
let openHeld = false;
let holdEdit = false;
let holdEditResponse = false;
let releaseEdit: (() => void) | null = null;
let unreadable = 0;
let pendingExport: string | null = null;
const exported: string[] = [];
let cancelNextExport = false;
let pendingContext: ContextItem[] | null = null;

let holdCommitments = false;
let releaseCommitments: (() => void) | undefined;

let failCommitments = false;
function commitmentsReply(listing: CommitmentsListing) {
  if (failCommitments) throw 'Commitments could not be read.';
  if (!holdCommitments) return listing;
  holdCommitments = false;
  return new Promise<CommitmentsListing>((resolve) => {
    releaseCommitments = () => resolve(listing);
  });
}
/** The checklist's rows are read by `list_next_call`. A hold of "the next
 * read of the commitments" takes whichever of the two reads comes first,
 * and `holdNextCall` takes this one only. The answer is what was read when
 * the command began, or when it is released if it was held `late`. */
function nextCallReply(read: () => NextCallListing) {
  const late = holdNextCallRead === 'late';
  const listing = read();
  if (holdNextCallRead || holdNextCallReads) {
    holdNextCallRead = false;
    return new Promise<NextCallListing>((resolve) => {
      const earlier = releaseNextCallRead;
      releaseNextCallRead = () => {
        earlier?.();
        resolve(late ? read() : listing);
      };
    });
  }
  if (!holdCommitments) return listing;
  holdCommitments = false;
  return new Promise<NextCallListing>((resolve) => {
    releaseCommitments = () => resolve(listing);
  });
}

let holdListing = false;
let releaseListing: (() => void) | undefined;

function listingReply(listing: KeptListing) {
  if (!holdListing) return listing;
  holdListing = false;
  return new Promise<KeptListing>((resolve) => {
    releaseListing = () => resolve(listing);
  });
}

/** Where a meeting holds the words, as `meeting_history/search.rs` finds it. */
function foundIn(meeting: KeptMeeting, words: string[]): FoundInMeeting {
  const hits: SearchHit[] = [];
  const offer = (
    place: SearchPlace,
    lines: { text: string; line?: number; echo?: boolean }[],
  ) => {
    const scored = lines.map((line) => ({
      ...line,
      words: words.filter((word) => line.text.toLowerCase().includes(word))
        .length,
    }));
    const [best] = [...scored].sort(
      (a, b) => b.words - a.words || Number(!!a.echo) - Number(!!b.echo),
    );
    if (!best?.words) return;
    const spoken =
      place === 'transcript' ? meeting.transcript[best.line!] : undefined;
    const speaker =
      spoken?.speakerId !== undefined
        ? resolveSpeakerLabel(
            spoken.speakerId,
            meeting.speakerNames,
            meeting.speakerMerges,
          )
        : meeting.sources === 'both' && spoken?.label
          ? { you: 'You', them: 'Them' }[spoken.label]
          : undefined;
    const more = scored.filter(
      (line) => line.words === words.length && !!line.echo === !!best.echo,
    ).length;
    hits.push({
      place,
      line: best.line,
      atMs:
        spoken?.atMs ??
        (place === 'cue' ? meeting.cues[best.line!].atMs : undefined),
      speaker,
      echo: best.echo || undefined,
      excerpt: best.text.trim().slice(0, 140),
      words: best.words,
      more: Math.max(0, more - 1) || undefined,
    });
  };
  const numbered = (text: string) =>
    text.split('\n').map((text, line) => ({ text, line }));
  offer(
    'transcript',
    meeting.transcript.map(({ text, echo }, line) => ({ text, echo, line })),
  );
  offer('notes', numbered(meeting.notes));
  offer(
    'meetingNotes',
    numbered(meeting.meetingNotesEdit ?? meeting.meetingNotes ?? '').map(
      ({ text, line }) => ({ text: text.replace(/^\s*([-*+]|#+) /, ''), line }),
    ),
  );
  offer(
    'cue',
    meeting.cues.flatMap((cue, line) => [
      { text: cue.question, line },
      { text: cue.evidence, line },
    ]),
  );
  offer('title', [{ text: meeting.title }]);
  offer('folder', [{ text: meeting.folder ?? '' }]);
  offer(
    'speaker',
    Object.entries(meeting.speakerNames ?? {}).map(([id, text]) => {
      const line = meeting.transcript.findIndex(
        (item) => item.speakerId === Number(id) && !item.echo,
      );
      return { text, line: line < 0 ? undefined : line };
    }),
  );
  const whole = hits.some((hit) => hit.words === words.length);
  return {
    id: meeting.id,
    revision: meeting.revision,
    whole,
    hits: whole
      ? hits.filter((hit) => hit.words === words.length)
      : hits.sort((a, b) => b.words - a.words),
  };
}

function toContextItem(meeting: KeptMeeting): ContextItem | null {
  const mn = (meeting.meetingNotesEdit ?? meeting.meetingNotes)?.trim() || '';
  const n = meeting.notes.trim();
  const excerpt =
    mn && n ? `Meeting notes:\n${mn}\n\nYour notes:\n${n}` : mn || n;
  if (!excerpt) return null;
  const date = new Date(meeting.startedAtMs).toISOString().slice(0, 10);
  return {
    provider: 'history',
    sourceId: meeting.id,
    title: meeting.title,
    sourceDate: date,
    excerpt: excerpt.slice(0, 2000),
    revision: meeting.revision,
  };
}

export function listForContext(): PickedNotes {
  if (availability === 'newer')
    throw 'Your meetings were saved by a newer TalkQTE. This version leaves them as they are; update TalkQTE to change them.';
  if (availability !== 'on')
    throw 'Saved meetings are not available in this launch.';
  const sorted = [...meetings].sort((a, b) => b.startedAtMs - a.startedAtMs);
  const items: ContextItem[] = [];
  let skipped = 0;
  for (const meeting of sorted) {
    const item = toContextItem(meeting);
    if (item && items.length < 200) items.push(item);
    else skipped++;
  }
  pendingContext = items;
  return {
    fileName: 'saved meetings',
    notes: items.map((item) => {
      const flat = item.excerpt.replace(/\s+/g, ' ').trim();
      return {
        sourceId: item.sourceId,
        title: item.title,
        sourceDate: item.sourceDate,
        preview: flat.length > 120 ? `${flat.slice(0, 120)}…` : flat,
      };
    }),
    skipped,
    asksForDates: false,
  };
}

export function hasPendingContext() {
  return pendingContext !== null;
}

export function cancelPendingContext() {
  pendingContext = null;
}

export function importPendingContext(ids: string[]) {
  const list = pendingContext ?? [];
  pendingContext = null;
  const selected = list.filter((item) => ids.includes(item.sourceId));
  for (const item of selected) {
    autoContextItems = autoContextItems.filter(
      (auto) => auto.sourceId !== item.sourceId,
    );
    dismissedAutoIds.delete(item.sourceId);
    manualContextItems.set(item.sourceId, structuredClone(item));
  }
  return {
    outcome: {
      added: selected.length,
      updated: 0,
      unchanged: 0,
      overLimit: 0,
      rejected: 0,
    },
    items: selected,
  };
}

const summary = (meeting: KeptMeeting): KeptSummary => ({
  id: meeting.id,
  title: meeting.title,
  revision: meeting.revision,
  startedAtMs: meeting.startedAtMs,
  durationMs: meeting.durationMs,
  sources: meeting.sources,
  hasMeetingNotes:
    (meeting.meetingNotesEdit ?? meeting.meetingNotes) !== undefined,
  hasNotes:
    !!meeting.notes.trim() ||
    !!(meeting.meetingNotesEdit ?? meeting.meetingNotes)?.trim(),
  ...(meeting.folder ? { folder: meeting.folder } : {}),
  archived: !!meeting.archived,
  ...(meeting.sharedWithAiApps ? { sharedWithAiApps: true } : {}),
});

function cleanFolderName(raw: string): string {
  const cleaned = raw.trim().replace(/\s+/g, ' ');
  if (!cleaned || cleaned.length > 80)
    throw 'Give the folder a name of up to 80 characters.';
  return cleaned;
}

/** As Rust: once a session is over, its marks are set aside for its save. */
let endedMarks = new Set<string>();
export function setEndedMarks(ids: string[]) {
  endedMarks = new Set(ids);
}

function fromSession(current: Snapshot, includeApplication: boolean) {
  const application = current.sources?.application;
  const both = !!(current.sources?.microphone && application);
  const speakerNames =
    current.speakerNames && Object.keys(current.speakerNames).length > 0
      ? structuredClone(current.speakerNames)
      : undefined;
  return {
    startedAtMs: Date.now() - current.elapsedMs,
    durationMs: current.elapsedMs,
    sources: both ? 'both' : application ? 'application' : 'microphone',
    application: includeApplication ? application : undefined,
    transcribedBy: 'Deepgram',
    transcript: current.transcript.map((line) => ({
      atMs: line.atMs,
      label:
        both && line.speakerId !== undefined
          ? ('them' as const)
          : both && (line.speaker === 'You' || line.speaker === 'Them')
            ? (line.speaker.toLowerCase() as 'you' | 'them')
            : undefined,
      ...(line.speakerId !== undefined ? { speakerId: line.speakerId } : {}),
      ...(endedMarks.has(line.id) ? { marked: true } : {}),
      text: line.text,
    })),
    ...(speakerNames ? { speakerNames } : {}),
    notes: current.notes,
    ...(current.focus.length ? { focus: [...current.focus] } : {}),
    cues: [],
  } satisfies Omit<KeptMeeting, 'id' | 'title' | 'revision'>;
}

export function resetAfterSessionKeep() {
  afterSessionKeep = 'auto';
  autoPriorContext = true;
}

/** Which of the session's text its saved meeting holds. */
export function savedText(session: number) {
  return sessionKept?.session === session ? sessionKept : null;
}

/** As a start does: an ended session's last edits go to its saved meeting, if
 * that still holds what the session stored. A blank field counts only when the
 * person emptied it. Returns what is stored then. */
export function addLastEdits(
  session: number,
  old: Snapshot,
  emptied: { notes: boolean; focus: boolean },
) {
  const stored = savedText(session);
  const meeting = meetings.find((item) => item.id === stored?.id);
  if (stored && meeting && meeting.notes === stored.notes) {
    if (old.notes.trim() || emptied.notes)
      meeting.notes = stored.notes = old.notes;
    if (old.focus.length > 0 || emptied.focus) stored.focus = [...old.focus];
    if (meeting.focus) meeting.focus = [...stored.focus];
  }
  return stored;
}

export function currentSavedId(session: number) {
  return sessionKept?.session === session ? sessionKept.id : null;
}

export function currentEndPrompt(session: number): EndPrompt | null {
  if (!endPrompt || endPrompt.session !== session) return null;
  return {
    session: endPrompt.session,
    state: endPrompt.state,
    transcriptLines: endPrompt.transcriptLines,
    hasNotes: endPrompt.hasNotes,
    ...(endPrompt.error ? { error: endPrompt.error } : {}),
  };
}

export function clearEndPrompt() {
  endPrompt = null;
}

function saveSessionMeeting(
  current: Snapshot,
  session: number,
  title: string,
  includeApplication: boolean,
): KeptMeeting {
  if (failNext) {
    const failure = failNext;
    failNext = null;
    throw failure;
  }
  const meeting: KeptMeeting = {
    id: (++next).toString(16).padStart(32, '0'),
    title,
    revision: 1,
    ...fromSession(current, includeApplication),
  };
  meetings.unshift(meeting);
  if (audioAttachFails) lostSessionAudio.add(meeting.id);
  if (audioAttachWaits) waitingSessionAudio.add(meeting.id);
  sessionKept = {
    id: meeting.id,
    notes: current.notes,
    focus: [...current.focus],
    topics: topicText(current),
    session,
    audioSaveError: audioAttachFails
      ? 'This session’s audio wasn’t saved.'
      : audioAttachWaits
        ? 'This session’s audio isn’t in the meeting yet. TalkQTE will try again.'
        : undefined,
  };
  // Like the native keep paths: only after the saved meeting is recorded,
  // with the notes it holds.
  preparedFixture.sessionKept(session, meeting.notes, meeting.focus ?? []);
  return meeting;
}

export function onSessionEnded(
  current: Snapshot,
  session: number,
  forceSave = false,
): { endPrompt: EndPrompt | null; changed: boolean } {
  const transcriptLines = current.transcript.length;
  const hasNotes = current.notes.trim().length > 0;
  if (
    location.search.includes('deleted-continuation') ||
    !current.live ||
    current.status !== 'ended' ||
    availability !== 'on' ||
    (transcriptLines === 0 && !hasNotes) ||
    (!forceSave && afterSessionKeep === 'off')
  ) {
    endPrompt = null;
    return { endPrompt: null, changed: false };
  }
  if (afterSessionKeep === 'auto' || forceSave) {
    const existing =
      sessionKept && sessionKept.session === session
        ? meetings.find((item) => item.id === sessionKept!.id)
        : undefined;
    if (existing) {
      endPrompt = {
        session,
        state: 'saved',
        transcriptLines,
        hasNotes,
        keptId: existing.id,
      };
      return { endPrompt: currentEndPrompt(session), changed: false };
    }
    try {
      const meeting = saveSessionMeeting(
        current,
        session,
        current.meetingTitle || defaultTitle(Date.now() - current.elapsedMs),
        false,
      );
      endPrompt = {
        session,
        state: 'saved',
        transcriptLines,
        hasNotes,
        keptId: meeting.id,
        error: sessionKept?.audioSaveError,
      };
      return { endPrompt: currentEndPrompt(session), changed: true };
    } catch (problem) {
      endPrompt = {
        session,
        state: 'ask',
        transcriptLines,
        hasNotes,
        keptId: null,
        error: typeof problem === 'string' ? problem : String(problem),
      };
      return { endPrompt: currentEndPrompt(session), changed: false };
    }
  }
  endPrompt = {
    session,
    state: 'ask',
    transcriptLines,
    hasNotes,
    keptId: null,
  };
  return { endPrompt: currentEndPrompt(session), changed: false };
}

/** Sends the payload the Rust test holds the native command to, for `id`. */
export function emitOpenMeeting(id: string) {
  const { event, payload } = openMeetingEvent;
  return emit(
    event,
    JSON.parse(JSON.stringify(payload).replace('fictional-meeting', id)),
  );
}

export function respondToEndPrompt(
  action: EndPromptAction,
  requestedSession: number,
  current: Snapshot,
  activeSession: number,
): {
  endPrompt: EndPrompt | null;
  changed: boolean;
  openId?: string;
  writeNotes?: boolean;
} {
  if (
    !endPrompt ||
    endPrompt.session !== requestedSession ||
    requestedSession !== activeSession
  ) {
    return { endPrompt: currentEndPrompt(activeSession), changed: false };
  }
  if (action === 'dismiss') {
    endPrompt = null;
    return { endPrompt: null, changed: false };
  }
  if (action === 'writeNotes') {
    if (endPrompt.transcriptLines === 0) {
      return { endPrompt: currentEndPrompt(activeSession), changed: false };
    }
    endPrompt = null;
    return { endPrompt: null, changed: false, writeNotes: true };
  }
  if (action === 'open') {
    const id = endPrompt.keptId;
    if (!id)
      return { endPrompt: currentEndPrompt(activeSession), changed: false };
    endPrompt = null;
    return { endPrompt: null, changed: false, openId: id };
  }
  if (action === 'keep') {
    const existing =
      sessionKept && sessionKept.session === activeSession
        ? meetings.find((item) => item.id === sessionKept!.id)
        : undefined;
    if (existing) {
      endPrompt = {
        ...endPrompt,
        state: 'kept',
        keptId: existing.id,
        error: undefined,
      };
      return { endPrompt: currentEndPrompt(activeSession), changed: false };
    }
    try {
      const meeting = saveSessionMeeting(
        current,
        activeSession,
        defaultTitle(Date.now() - current.elapsedMs),
        false,
      );
      endPrompt = {
        ...endPrompt,
        state: 'kept',
        keptId: meeting.id,
        error: sessionKept?.audioSaveError,
      };
      return { endPrompt: currentEndPrompt(activeSession), changed: true };
    } catch (problem) {
      endPrompt = {
        ...endPrompt,
        state: 'ask',
        error: typeof problem === 'string' ? problem : String(problem),
      };
      return { endPrompt: currentEndPrompt(activeSession), changed: false };
    }
  }
  if (action === 'delete') {
    const id = endPrompt.keptId;
    if (!id) {
      endPrompt = null;
      return { endPrompt: null, changed: false };
    }
    if (failNext) {
      const problem = failNext;
      failNext = null;
      endPrompt = { ...endPrompt, error: problem };
      return { endPrompt: currentEndPrompt(activeSession), changed: false };
    }
    meetings = meetings.filter((item) => item.id !== id);
    if (sessionKept?.id === id) sessionKept = null;
    pendingExport = null;
    endPrompt = null;
    return { endPrompt: null, changed: true };
  }
  return { endPrompt: currentEndPrompt(activeSession), changed: false };
}

// Scripted rendering evidence only: native accounting, CAS and citation
// validation are tested in Rust, not established by this browser stand-in.
let savedNotesNonce = 0;
const savedNotesPlans = new Map<string, { id: string; revision: number }>();
let holdSavedNotes = false;
let releaseSavedNotes: (() => void) | undefined;
const savedNotesSends = new Map<string, number>();
declare global {
  interface Window {
    savedNotesTest: { hold: () => void; release: () => void };
  }
}
window.savedNotesTest = {
  hold: () => {
    holdSavedNotes = true;
  },
  release: () => {
    releaseSavedNotes?.();
    releaseSavedNotes = undefined;
  },
};

/** For other stand-ins: the notebook did not ask for this, so `calls` omits it. */
export function storedMeeting(id: string) {
  const meeting = meetings.find((item) => item.id === id);
  if (!meeting) throw 'That meeting is no longer saved.';
  return structuredClone(meeting);
}

export function command(
  name: string,
  args: unknown,
  current: () => Snapshot,
  session: () => number,
): unknown {
  if (holdWrite === name) {
    holdWrite = null;
    return new Promise<void>((resolve) => {
      releaseWrite = resolve;
    }).then(() => command(name, args, current, session));
  }
  calls.push({ command: name, args: structuredClone(args) });
  if (name === 'replace_saved_notes') pendingExport = null;
  if (
    failNext &&
    name !== 'meeting_history_status' &&
    name !== 'kept_meetings' &&
    name !== 'meetings_for_ai_apps_status' &&
    name !== 'list_next_call'
  ) {
    const failure = failNext;
    failNext = null;
    throw failure;
  }
  const words = (query: string | null) => [
    ...new Set((query ?? '').toLowerCase().split(/\s+/).filter(Boolean)),
  ];
  switch (name) {
    case 'meeting_history_status': {
      const kept =
        sessionKept && sessionKept.session === session()
          ? meetings.find((meeting) => meeting.id === sessionKept!.id)
          : undefined;
      return {
        availability,
        deletedContinuation: location.search.includes('deleted-continuation'),
        afterSessionKeep,
        autoPriorContext: availability === 'labRun' ? false : autoPriorContext,
        session: session(),
        kept: kept && {
          audioSaveError: sessionKept!.audioSaveError,
          id: kept.id,
          title: kept.title,
          changed:
            current().notes !== sessionKept!.notes ||
            topicText(current()) !== sessionKept!.topics,
        },
        ...(kept ? {} : unsaved),
        recovery: recovery && {
          offerId,
          retryOf: retryRecovery && offerId === 1 ? 0 : undefined,
          startedAtMs: recovery.startedAtMs,
          durationMs: recovery.durationMs,
          lines: recovery.transcript.length,
          continuesKept: deletedDuringRecovery && offerId === 0,
          uncertainSource:
            location.search.includes('two-recoveries') && offerId === 0,
          waiting: waitingRecoveries,
        },
      };
    }
    case 'kept_meeting_audio_parts': {
      const meeting = meetings.find(
        (item) => item.id === (args as { id: string }).id,
      );
      return structuredClone(
        (meeting && preloaded.standInAudio?.[meeting.title]) ?? [],
      );
    }
    case 'kept_meeting_missing_audio': {
      const { id } = args as { id: string };
      const meeting = meetings.find((item) => item.id === id);
      const title = meeting?.title ?? '';
      return structuredClone({
        lost: lostSessionAudio.has(id)
          ? [0]
          : (preloaded.standInMissingAudio?.[title] ?? []),
        waiting: waitingSessionAudio.has(id)
          ? [0]
          : (preloaded.standInWaitingAudio?.[title] ?? []),
      });
    }
    case 'kept_meeting_audio': {
      // A synthetic tone, whichever part or track: no recording is used.
      return fetch(fictionalTone).then((response) => response.arrayBuffer());
    }
    case 'answer_recovery': {
      const { keep } = args as { keep: boolean };
      const found = recovery;
      if (!found) return null;
      if ((args as { offerId: number }).offerId !== offerId)
        throw new Error('Stale offer');
      if (location.search.includes('recovery-of-current')) {
        // It became part of the open meeting, so it is withdrawn.
        recovery = null;
        offerId++;
        void emit('meeting-history:changed');
        throw 'The recovery you answered is part of the meeting open now, so nothing was changed. It is saved or discarded with that meeting.';
      }
      if (offerId === 0 && (deletedDuringRecovery || retryRecovery)) {
        // A failed answer can advance to an independent checkpoint, or
        // offer a retry with a fresh decision ID for the same checkpoint.
        offerId++;
        if (deletedDuringRecovery)
          recovery = {
            ...found,
            title: 'Fictional winter planning',
            durationMs: 120000,
            transcript: [
              { atMs: 1000, text: 'Order the winter seeds.' },
              { atMs: 3000, text: 'Use the winter catalogue.' },
            ],
          };
        void emit('meeting-history:changed');
        throw deletedDuringRecovery
          ? 'This meeting changed. Reopen it before saving your edit.'
          : 'The meeting could not be saved. Nothing was changed.';
      }
      recovery =
        location.search.includes('two-recoveries') && offerId === 0
          ? { ...found, durationMs: 120000 }
          : waitingRecoveries > 0
            ? { ...found, durationMs: 60_000 * waitingRecoveries-- }
            : null;
      offerId++;
      if (!keep) return null;
      const id = window.historyTest.add(found);
      return summary(meetings.find((meeting) => meeting.id === id)!);
    }
    case 'set_after_session_keep':
      afterSessionKeep = (args as { mode: AfterSessionKeep }).mode;
      return null;
    case 'set_auto_prior_context':
      autoPriorContext = (args as { enabled: boolean }).enabled;
      return null;
    case 'keep_meeting_in_history': {
      if (
        (args as { newTranscriptSession?: string }).newTranscriptSession ===
          current().session &&
        location.search.includes('deleted-continuation')
      ) {
        return summary(
          saveSessionMeeting(
            { ...current(), notes: '', focus: [] },
            session(),
            'New transcript',
            false,
          ),
        );
      }
      const { title, includeApplication } = args as {
        title: string;
        includeApplication: boolean;
      };
      const trimmed = title.trim();
      if (!trimmed) throw 'Give the meeting a title of up to 200 characters.';
      const snapshot = current();
      if (snapshot.transcript.length === 0 && !snapshot.notes.trim())
        throw 'Nothing to keep yet.';
      const meeting = saveSessionMeeting(
        snapshot,
        session(),
        trimmed,
        includeApplication,
      );
      endPrompt = null;
      return summary(meeting);
    }
    case 'update_kept_session_meeting': {
      const meeting = meetings.find((item) => item.id === sessionKept?.id);
      if (!meeting) throw 'That meeting is no longer saved.';
      if (meeting.notes !== sessionKept!.notes)
        throw 'The saved meeting has been changed since, so it was left as it is. Copy your text from here to keep it, or return to Notebook and discard your changes.';
      meeting.notes = current().notes;
      meeting.revision += 1;
      sessionKept!.notes = current().notes;
      sessionKept!.focus = [...current().focus];
      sessionKept!.topics = topicText(current());
      // As Rust does once the update is written.
      void emit('meeting-history:changed');
      return summary(meeting);
    }
    case 'kept_meetings': {
      const query = words((args as { query: string | null }).query);
      if (availability !== 'on')
        return listingReply({
          availability,
          meetings: [],
          folders: [],
          unreadable: 0,
          openCommitments: 0,
        });
      const matching = meetings.filter((meeting) => {
        const text = [
          meeting.title,
          meeting.folder ?? '',
          meeting.notes,
          meeting.meetingNotesEdit ?? meeting.meetingNotes ?? '',
          ...Object.values(meeting.speakerNames ?? {}),
          ...meeting.transcript.map((line) => line.text),
          ...meeting.cues.flatMap((cue) => [cue.question, cue.evidence]),
        ]
          .join('\n')
          .toLowerCase();
        return query.every((word) => text.includes(word));
      });
      return listingReply({
        availability,
        meetings: matching.map(summary),
        ...(query.length && {
          searchWords: query,
          found: matching
            .slice(0, 200)
            .map((meeting) => foundIn(meeting, query)),
        }),
        folders: [...folders],
        unreadable,
        openCommitments: meetings
          .flatMap((meeting) =>
            (meeting.commitments ?? [])
              .map((item) => projectCommitmentRecord(meeting, item))
              .concat(
                linesKept(meeting).map((item) => lineRecord(meeting, item)),
              ),
          )
          .filter((item) => item.status === 'open' && !item.needsReconfirmation)
          .length,
      });
    }
    case 'open_kept_meeting': {
      if (unreadableMeetings.has((args as { id: string }).id))
        throw 'That meeting could not be read.';
      const response = storedMeeting((args as { id: string }).id);
      if (holdOpen) {
        holdOpen = false;
        openHeld = true;
        const late = holdOpenLate;
        holdOpenLate = false;
        return new Promise((resolve) => {
          releaseOpen = () => {
            openHeld = false;
            resolve(
              late ? storedMeeting((args as { id: string }).id) : response,
            );
          };
        });
      }
      return response;
    }
    case 'saved_notes_plan': {
      const { source, includeNotes } = args as {
        source: { id: string; revision: number };
        includeNotes: boolean;
      };
      const meeting = meetings.find(
        (item) => item.id === source.id && item.revision === source.revision,
      );
      if (!meeting) throw 'This saved meeting changed. Review again.';
      if (meeting.transcriptCut)
        throw 'The saved transcript omits earlier lines.';
      const sentAttempts = savedNotesSends.get(meeting.id) ?? 0;
      if (sentAttempts >= 2)
        throw 'This app run has used both notes attempts. No summary was replaced.';
      const ticket = `fictional-reviewed-${++savedNotesNonce}`;
      savedNotesPlans.set(ticket, source);
      return {
        source,
        title: meeting.title,
        ticket,
        transcriptCut: meeting.transcriptCut ?? null,
        usage: {
          sentAttempts,
          reservedMicroUsd: sentAttempts * 100_000,
          unpriced: false,
          pending: false,
        },
        plan: {
          transcriptLines: meeting.transcript.filter((line) => line.text.trim())
            .length,
          noteLines: includeNotes
            ? meeting.notes.split('\n').length
            : undefined,
          minutes: 1,
          kilobytes: 3,
          providerName: 'Anthropic',
          model: currentPreferences().notesModelNotice
            ? currentPreferences().effectiveNotesModel
            : 'fictional-model',
          destination: 'api.anthropic.com',
          likelyMicroUsd: 50_000,
          worstMicroUsd: 100_000,
          fingerprint: ticket,
          modelNotice: currentPreferences().notesModelNotice,
        },
      };
    }
    case 'cancel_saved_notes': {
      savedNotesPlans.delete((args as { ticket: string }).ticket);
      return;
    }
    case 'write_saved_notes': {
      const { source, ticket } = args as {
        source: { id: string; revision: number };
        ticket: string;
      };
      if (!savedNotesPlans.has(ticket))
        throw 'The reviewed request changed. Review again.';
      if (currentPreferences().notesModelNotice)
        throw 'The meeting notes model you chose was retired. Nothing was sent.';
      const meeting = meetings.find(
        (item) => item.id === source.id && item.revision === source.revision,
      );
      if (!meeting) throw 'The saved meeting changed.';
      savedNotesSends.set(source.id, (savedNotesSends.get(source.id) ?? 0) + 1);
      const response = {
        source,
        ticket,
        providerName: 'Anthropic',
        model: 'fictional-model',
        draft: {
          markdown: '## Summary\n\n- Check the fictional seed order.',
          items: [
            {
              section: 'summary',
              text: 'Check the fictional seed order.',
              sources: [
                {
                  label: 'transcript 00:01',
                  text: meeting.transcript[0].text,
                  sourceIndex: 0,
                },
              ],
            },
          ],
        },
      };
      if (holdSavedNotes) {
        holdSavedNotes = false;
        return new Promise((resolve, reject) => {
          releaseSavedNotes = () =>
            savedNotesPlans.has(ticket)
              ? resolve(response)
              : reject('Cancelled; no summary was replaced.');
        });
      }
      return response;
    }
    case 'replace_saved_notes': {
      const { source, ticket, markdown } = args as {
        source: { id: string; revision: number };
        ticket: string;
        markdown: string;
      };
      const meeting = meetings.find(
        (item) => item.id === source.id && item.revision === source.revision,
      );
      if (!meeting || !savedNotesPlans.has(ticket))
        throw 'The saved meeting or reviewed draft changed.';
      meeting.meetingNotesEdit = markdown;
      meeting.notesRevision = (meeting.notesRevision ?? 1) + 1;
      meeting.meetingNotesGeneration = {
        provider: 'Anthropic',
        model: 'fictional-model',
        sourceRevision: source.revision,
        checkedMarkdown: '## Summary\n\n- Check the fictional seed order.',
        personEdited:
          markdown !== '## Summary\n\n- Check the fictional seed order.',
      };
      meeting.revision++;
      savedNotesPlans.delete(ticket);
      pendingExport = null;
      return structuredClone(meeting);
    }
    case 'remove_kept_screens':
      return screens.removeKept(
        () => meetings.find((item) => item.id === (args as { id: string }).id),
        args,
      );
    case 'kept_screen_picture':
      return screens.picture(args);
    case 'save_kept_screen_picture':
      return screens.savePicture(args);
    case 'set_kept_line_mark': {
      if (holdEdit) {
        holdEdit = false;
        return new Promise((resolve, reject) => {
          releaseEdit = () => {
            try {
              resolve(command(name, args, current, session));
            } catch (error) {
              reject(error);
            }
          };
        });
      }
      const { id, revision, index, marked } = args as {
        id: string;
        revision: number;
        index: number;
        marked: boolean;
      };
      const meeting = meetings.find((item) => item.id === id);
      if (!meeting) throw 'That meeting is no longer saved.';
      const line = meeting.transcript[index];
      if (meeting.revision !== revision || !line || (marked && line.echo))
        throw 'This meeting changed, so its marks were left as they are. Try again.';
      if (marked) line.marked = true;
      else delete line.marked;
      return null;
    }
    case 'edit_kept_meeting_notes': {
      if (holdEdit) {
        holdEdit = false;
        return new Promise((resolve, reject) => {
          releaseEdit = () => {
            try {
              resolve(command(name, args, current, session));
            } catch (error) {
              reject(error);
            }
          };
        });
      }
      const { id, revision, edit } = args as {
        id: string;
        revision: number;
        edit: string | null;
      };
      const meeting = meetings.find((item) => item.id === id);
      if (!meeting) throw 'That meeting is no longer saved.';
      if (meeting.revision !== revision)
        throw 'This meeting changed. Reopen it before saving your edit.';
      if (
        meeting.meetingNotes === undefined &&
        meeting.meetingNotesGeneration === undefined
      )
        throw 'No kept meeting notes to edit.';
      if (
        edit !== null &&
        (!edit.trim() ||
          [...edit].length > 40_000 ||
          /[\p{Cc}]/u.test(edit.replace(/[\r\n\t]/g, '')))
      )
        throw 'Use 1 to 40,000 characters of meeting notes.';
      if (edit === null) {
        delete meeting.meetingNotesEdit;
        delete meeting.meetingNotesGeneration;
      } else {
        meeting.meetingNotesEdit = edit;
        if (meeting.meetingNotesGeneration)
          meeting.meetingNotesGeneration.personEdited =
            edit !== meeting.meetingNotesGeneration.checkedMarkdown;
      }
      meeting.notesRevision = (meeting.notesRevision ?? 1) + 1;
      meeting.revision += 1;
      pendingExport = null;
      const response = structuredClone(meeting);
      if (holdEditResponse) {
        holdEditResponse = false;
        return new Promise((resolve) => {
          releaseEdit = () => resolve(response);
        });
      }
      return response;
    }
    case 'rename_kept_meeting': {
      const { id, title } = args as { id: string; title: string };
      const meeting = meetings.find((item) => item.id === id);
      if (!meeting) throw 'That meeting is no longer saved.';
      if (!title.trim())
        throw 'Give the meeting a title of up to 200 characters.';
      meeting.title = title.trim().replace(/\s+/g, ' ');
      meeting.revision += 1;
      pendingExport = null;
      return summary(meeting);
    }
    case 'rename_kept_meeting_speaker': {
      const { id, speakerId, name } = args as {
        id: string;
        speakerId: number;
        name: string;
      };
      const meeting = meetings.find((item) => item.id === id);
      if (!meeting) throw 'That meeting is no longer saved.';
      const normalized = name.trim().replace(/\s+/g, ' ');
      if ([...normalized].length > 80 || /[\p{Cc}]/u.test(name)) {
        throw 'Give the speaker a name of up to 80 characters.';
      }
      const fallback = `Speaker ${speakerId + 1}`;
      const nextNames = { ...(meeting.speakerNames ?? {}) };
      if (!normalized || normalized === fallback) {
        delete nextNames[speakerId];
      } else {
        nextNames[speakerId] = normalized;
      }
      meeting.speakerNames =
        Object.keys(nextNames).length > 0 ? nextNames : undefined;
      meeting.revision += 1;
      pendingExport = null;
      return structuredClone(meeting);
    }
    case 'merge_kept_meeting_speaker':
    case 'unmerge_kept_meeting_speaker': {
      const { id, speakerId, intoSpeakerId } = args as {
        id: string;
        speakerId: number;
        intoSpeakerId?: number;
      };
      const meeting = meetings.find((item) => item.id === id);
      if (!meeting) throw 'That meeting is no longer saved.';
      const heard = (speaker: number) =>
        meeting.transcript.some((line) => line.speakerId === speaker);
      let next: Record<number, number>;
      try {
        if (name === 'merge_kept_meeting_speaker') {
          if (!heard(speakerId) || !heard(intoSpeakerId!)) throw new Error();
          next = previewMergeSpeakers(
            meeting.speakerMerges,
            speakerId,
            intoSpeakerId!,
          );
        } else {
          if (meeting.speakerMerges?.[speakerId] === undefined)
            throw new Error();
          next = { ...meeting.speakerMerges };
          delete next[speakerId];
        }
      } catch {
        throw 'Those speakers can no longer be joined or split. Reopen the meeting and try again.';
      }
      meeting.speakerMerges = Object.keys(next).length > 0 ? next : undefined;
      meeting.revision += 1;
      pendingExport = null;
      return structuredClone(meeting);
    }
    case 'meetings_for_ai_apps_status':
      if (aiApps.unreadable) throw 'Only the notebook can change this.';
      return aiAppsStatus();
    case 'set_meetings_for_ai_apps': {
      // As Rust: where settings are not saved, nothing can be turned on.
      if (aiApps.fixed)
        throw 'Settings are not being saved, so this cannot be changed.';
      aiApps.on = (args as { on: boolean }).on;
      return aiAppsStatus();
    }
    case 'set_kept_meeting_shared_with_ai_apps': {
      const { id, shared } = args as { id: string; shared: boolean };
      const meeting = meetings.find((item) => item.id === id);
      if (!meeting) throw 'That meeting is no longer saved.';
      if (shared) meeting.sharedWithAiApps = true;
      else delete meeting.sharedWithAiApps;
      meeting.revision += 1;
      pendingExport = null;
      return summary(meeting);
    }
    case 'set_kept_meeting_archived': {
      const { id, archived } = args as { id: string; archived: boolean };
      const meeting = meetings.find((item) => item.id === id);
      if (!meeting) throw 'That meeting is no longer saved.';
      meeting.archived = archived;
      meeting.revision += 1;
      if (archived) {
        removeHistoryContextItem(id);
      } else {
        dismissedAutoIds.delete(id);
      }
      return summary(meeting);
    }
    case 'delete_kept_meeting': {
      const { id } = args as { id: string };
      if (!meetings.some((item) => item.id === id))
        throw 'That meeting is no longer saved.';
      meetings = meetings.filter((item) => item.id !== id);
      if (removedCommitment?.id.meetingId === id) removedCommitment = null;
      deletionCounter += 1;
      seriesList = seriesList
        .map((s) => ({
          ...s,
          meetingIds: s.meetingIds.filter((mid) => mid !== id),
        }))
        .filter((s) => s.meetingIds.length >= 2);
      dropUnlinkedPairs();
      pruneNextCall();
      autoContextItems = autoContextItems.filter(
        (item) => item.sourceId !== id,
      );
      manualContextItems.delete(id);
      dismissedAutoIds.delete(id);
      if (sessionKept?.id === id) sessionKept = null;
      if (endPrompt?.keptId === id) endPrompt = null;
      pendingExport = null;
      return null;
    }
    case 'delete_all_kept_meetings': {
      const count = meetings.length;
      preparedFixture.clear();
      meetings = [];
      removedCommitment = null;
      folders = [];
      seriesList = [];
      pairs = [];
      nextCall = [];
      writeNextCall();
      deletionCounter += 1;
      autoContextItems = [];
      manualContextItems.clear();
      dismissedAutoIds.clear();
      sessionKept = null;
      endPrompt = null;
      unreadable = 0;
      availability = 'on';
      pendingExport = null;
      return count;
    }
    case 'create_meeting_folder': {
      if (availability === 'newer')
        throw 'Your meetings were saved by a newer TalkQTE. This version leaves them as they are; update TalkQTE to change them.';
      if (availability !== 'on')
        throw 'Saved meetings are not available in this launch.';
      const clean = cleanFolderName((args as { name: string }).name);
      if (folders.some((f) => f.toLowerCase() === clean.toLowerCase()))
        throw 'A folder with that name already exists.';
      folders.push(clean);
      return [...folders];
    }
    case 'rename_meeting_folder': {
      if (availability === 'newer')
        throw 'Your meetings were saved by a newer TalkQTE. This version leaves them as they are; update TalkQTE to change them.';
      if (availability !== 'on')
        throw 'Saved meetings are not available in this launch.';
      const { oldName, newName } = args as { oldName: string; newName: string };
      const idx = folders.findIndex(
        (f) => f.toLowerCase() === oldName.trim().toLowerCase(),
      );
      if (idx === -1) throw 'That folder no longer exists.';
      const clean = cleanFolderName(newName);
      if (
        folders.some(
          (f, i) => i !== idx && f.toLowerCase() === clean.toLowerCase(),
        )
      )
        throw 'A folder with that name already exists.';
      const canonicalOld = folders[idx];
      folders[idx] = clean;
      for (const meeting of meetings) {
        if (meeting.folder?.toLowerCase() === canonicalOld.toLowerCase()) {
          meeting.folder = clean;
          meeting.revision += 1;
        }
      }
      pendingExport = null;
      return [...folders];
    }
    case 'delete_meeting_folder': {
      if (availability === 'newer')
        throw 'Your meetings were saved by a newer TalkQTE. This version leaves them as they are; update TalkQTE to change them.';
      if (availability !== 'on')
        throw 'Saved meetings are not available in this launch.';
      const { name } = args as { name: string };
      const idx = folders.findIndex(
        (f) => f.toLowerCase() === name.trim().toLowerCase(),
      );
      if (idx === -1) throw 'That folder no longer exists.';
      const canonical = folders[idx];
      folders.splice(idx, 1);
      for (const meeting of meetings) {
        if (meeting.folder?.toLowerCase() === canonical.toLowerCase()) {
          delete meeting.folder;
          meeting.revision += 1;
        }
      }
      pendingExport = null;
      return [...folders];
    }
    case 'position_kept_meeting': {
      if (nextPositionFailure !== null) {
        const failure = nextPositionFailure;
        nextPositionFailure = null;
        throw failure;
      }
      if (availability !== 'on')
        throw 'Saved meetings are not available in this launch.';
      const { id, folder, anchorId, placement } = args as {
        id: string;
        folder: string | null;
        anchorId: string | null;
        placement: 'before' | 'after';
      };
      const meeting = meetings.find((item) => item.id === id);
      const canonical =
        folder === null
          ? null
          : folders.find((f) => f.toLowerCase() === folder.toLowerCase());
      if (!meeting || anchorId === id) throw 'That meeting is no longer saved.';
      if (canonical === undefined) throw 'That folder no longer exists.';
      if (
        anchorId &&
        !meetings.some(
          (item) => item.id === anchorId && (item.folder ?? null) === canonical,
        )
      )
        throw 'That meeting is no longer saved.';
      meetings = meetings.filter((item) => item.id !== id);
      if (canonical === null) delete meeting.folder;
      else meeting.folder = canonical;
      meeting.revision++;
      const anchor = anchorId
        ? meetings.findIndex((item) => item.id === anchorId)
        : -1;
      let insert = meetings.length;
      if (anchor >= 0) insert = anchor + Number(placement === 'after');
      else {
        for (let i = meetings.length - 1; i >= 0; i--)
          if ((meetings[i].folder ?? null) === canonical) {
            insert = i + 1;
            break;
          }
      }
      meetings.splice(insert, 0, meeting);
      pendingExport = null;
      return summary(meeting);
    }
    case 'set_kept_meeting_folder': {
      if (availability === 'newer')
        throw 'Your meetings were saved by a newer TalkQTE. This version leaves them as they are; update TalkQTE to change them.';
      if (availability !== 'on')
        throw 'Saved meetings are not available in this launch.';
      const { id, folder } = args as { id: string; folder: string | null };
      const meeting = meetings.find((item) => item.id === id);
      if (!meeting) throw 'That meeting is no longer saved.';
      if (folder === null) {
        delete meeting.folder;
      } else {
        const clean = cleanFolderName(folder);
        const match = folders.find(
          (f) => f.toLowerCase() === clean.toLowerCase(),
        );
        if (!match) throw 'That folder no longer exists.';
        meeting.folder = match;
      }
      meeting.revision += 1;
      meetings = meetings.filter((item) => item.id !== id);
      let insert = meetings.length;
      for (let i = meetings.length - 1; i >= 0; i--)
        if ((meetings[i].folder ?? null) === (meeting.folder ?? null)) {
          insert = i + 1;
          break;
        }
      meetings.splice(insert, 0, meeting);
      pendingExport = null;
      return summary(meeting);
    }
    case 'kept_meeting_export_preview': {
      const { id, selection } = args as {
        id: string;
        selection?: ExportSelection;
      };
      const meeting = meetings.find((item) => item.id === id);
      if (!meeting) throw 'That meeting is no longer saved.';
      const flat = (text: string) => text.trim().replace(/\s+/g, ' ');
      const source =
        meeting.sources === 'microphone'
          ? 'Microphone'
          : meeting.sources === 'application'
            ? meeting.application
              ? `Application (${flat(meeting.application)})`
              : 'Application'
            : meeting.application
              ? `Microphone and ${flat(meeting.application)}`
              : 'Microphone and system audio';
      const lines = [
        `# ${flat(meeting.title)}`,
        '',
        `Length ${clockTime(meeting.durationMs)} · ${source}`,
        '',
        '## Notes',
        '',
        meeting.notes.trim() ? meeting.notes : 'None.',
      ];
      // Like meeting_history::Meeting::markdown: focus follows the notes.
      if (meeting.focus?.length) {
        lines.push('', '## Focus', '');
        for (const line of meeting.focus) lines.push(`- ${flat(line)}`);
      }
      if (meeting.meetingNotes !== undefined) {
        lines.push('', meeting.meetingNotesEdit ?? meeting.meetingNotes);
      }
      const includeCues = selection?.includeCues ?? true;
      const includeTranscript = selection?.includeTranscript ?? true;
      if (includeCues) {
        const cueSet = selection?.cueIndices
          ? new Set(selection.cueIndices)
          : null;
        const selectedCues = meeting.cues.filter(
          (_, idx) => cueSet === null || cueSet.has(idx),
        );
        lines.push('', '## Cues shown', '');
        if (selectedCues.length === 0) {
          lines.push('None.');
        } else {
          for (const cue of selectedCues) {
            const ev = cue.evidence.trim()
              ? ` (from: "${flat(cue.evidence)}")`
              : '';
            lines.push(
              `- ${clockTime(cue.atMs)} · ${flat(cue.kind)}: ${flat(cue.question)}${ev}`,
            );
          }
        }
      }
      if (includeTranscript) {
        const hasDiarized = meeting.transcript.some(
          (line) => line.speakerId !== undefined,
        );
        const lineSet = selection?.transcriptIndices
          ? new Set(selection.transcriptIndices)
          : null;
        const selectedLines = meeting.transcript.filter(
          (_, idx) => lineSet === null || lineSet.has(idx),
        );
        lines.push('', '## Transcript', '');
        if (meeting.transcribedBy) {
          lines.push(
            hasDiarized
              ? `Transcribed by ${flat(meeting.transcribedBy)}.`
              : `Transcribed by ${flat(meeting.transcribedBy)}. Speakers are not identified.`,
            '',
          );
        }
        if (selectedLines.length === 0) {
          lines.push('None.');
        } else {
          for (const line of selectedLines) {
            const speakerLabel =
              line.speakerId !== undefined
                ? flat(
                    resolveSpeakerLabel(
                      line.speakerId,
                      meeting.speakerNames,
                      meeting.speakerMerges,
                    ),
                  )
                : null;
            const label =
              meeting.sources === 'both'
                ? line.echo
                  ? ' You (likely an echo of Them):'
                  : line.label === 'you'
                    ? ' You:'
                    : speakerLabel
                      ? ` ${speakerLabel}:`
                      : line.label === 'them'
                        ? ' Them:'
                        : ''
                : speakerLabel
                  ? ` ${speakerLabel}:`
                  : '';
            lines.push(`- ${clockTime(line.atMs)}${label} ${flat(line.text)}`);
          }
        }
      }
      pendingExport = `${lines.join('\n')}\n`;
      return pendingExport;
    }
    case 'export_kept_meeting': {
      if (!pendingExport)
        throw 'Review the export before choosing a destination.';
      if (cancelNextExport) {
        cancelNextExport = false;
        return false;
      }
      exported.push(pendingExport);
      pendingExport = null;
      return true;
    }
    case 'list_meeting_series': {
      return {
        availability,
        series: availability === 'on' ? structuredClone(seriesList) : [],
        deletionCounter,
      };
    }
    case 'create_meeting_series': {
      if (availability !== 'on')
        throw 'Saved meetings are not available in this launch.';
      const { name: rawName, members } = args as {
        name: string;
        members: MeetingRef[];
      };
      const cleanName = rawName.trim().replace(/\s+/g, ' ');
      if (!cleanName || cleanName.length > 120)
        throw 'Give the series a short name.';
      if (!Array.isArray(members) || members.length < 2)
        throw 'Choose at least two different saved meetings to link.';
      const seen = new Set<string>();
      for (const m of members) {
        if (seen.has(m.id))
          throw 'Choose at least two different saved meetings to link.';
        seen.add(m.id);
        const found = meetings.find((item) => item.id === m.id);
        if (!found) throw 'That meeting is no longer saved.';
        if (found.revision !== m.revision)
          throw 'That meeting changed while you were choosing. Review the updated list and try again.';
      }
      const created: MeetingSeries = {
        id: `s${(++nextSeries).toString(16).padStart(31, '0')}`,
        name: cleanName,
        meetingIds: members.map((m) => m.id),
      };
      seriesList.push(created);
      return structuredClone(created);
    }
    case 'add_meetings_to_series': {
      if (availability !== 'on')
        throw 'Saved meetings are not available in this launch.';
      const { seriesId, members } = args as {
        seriesId: string;
        members: MeetingRef[];
      };
      const target = seriesList.find((s) => s.id === seriesId);
      if (!target) throw 'That series no longer exists.';
      if (!Array.isArray(members) || members.length === 0)
        throw 'Choose at least one saved meeting to add.';
      const seen = new Set<string>();
      for (const m of members) {
        if (seen.has(m.id) || target.meetingIds.includes(m.id))
          throw 'Choose different saved meetings that are not already in this series.';
        seen.add(m.id);
        const found = meetings.find((item) => item.id === m.id);
        if (!found) throw 'That meeting is no longer saved.';
        if (found.revision !== m.revision)
          throw 'That meeting changed while you were choosing. Review the updated list and try again.';
      }
      target.meetingIds.push(...members.map((m) => m.id));
      return structuredClone(target);
    }
    case 'unlink_meeting_from_series': {
      if (availability !== 'on')
        throw 'Saved meetings are not available in this launch.';
      const { seriesId, meetingId } = args as {
        seriesId: string;
        meetingId: string;
      };
      const idx = seriesList.findIndex((s) => s.id === seriesId);
      if (idx === -1) throw 'That series no longer exists.';
      const memberIdx = seriesList[idx].meetingIds.indexOf(meetingId);
      if (memberIdx === -1) throw 'That meeting is no longer in this series.';
      seriesList[idx].meetingIds.splice(memberIdx, 1);
      // As Rust does: what was ticked under the link goes in the same
      // write, and the page is told that saved history changed.
      void emit('meeting-history:changed');
      if (seriesList[idx].meetingIds.length < 2) {
        seriesList.splice(idx, 1);
        dropUnlinkedPairs();
        pruneNextCall();
        return null;
      }
      dropUnlinkedPairs();
      pruneNextCall();
      return structuredClone(seriesList[idx]);
    }
    case 'read_meeting_series_loose_ends': {
      if (availability !== 'on')
        throw 'Saved meetings are not available in this launch.';
      const { seriesId } = args as { seriesId: string };
      const target = seriesList.find((s) => s.id === seriesId);
      if (!target) throw 'That series no longer exists.';
      const entries: { order: number; entry: SeriesMeetingEntry }[] = [];
      const sources: MeetingRef[] = [];
      for (let i = 0; i < target.meetingIds.length; i++) {
        const mid = target.meetingIds[i];
        const meeting = meetings.find((item) => item.id === mid);
        if (!meeting) throw 'That meeting is no longer saved.';
        // One linked meeting that cannot be read refuses the whole page.
        if (unreadableMeetings.has(meeting.id))
          throw 'That meeting could not be read.';
        sources.push({ id: meeting.id, revision: meeting.revision });
        entries.push({ order: i, entry: extractMeetingLooseEnds(meeting) });
      }
      entries.sort((a, b) => {
        if (b.entry.startedAtMs !== a.entry.startedAtMs) {
          return b.entry.startedAtMs - a.entry.startedAtMs;
        }
        return a.order - b.order;
      });
      const result: SeriesLooseEnds = {
        series: structuredClone(target),
        provenance: {
          seriesId: target.id,
          deletionCounter,
          sources,
        },
        meetings: entries.map((e) => e.entry),
        changes: [],
        commitments: [],
        chosen: { questions: [], commitments: [] },
      };
      // The open commitments of the linked meetings and of no other, newest
      // meeting first and then newest confirmed: the rows are built from the
      // members, then matched against what is stored.
      pruneNextCall();
      for (const { meetingId } of result.meetings) {
        const meeting = meetings.find((item) => item.id === meetingId)!;
        result.commitments.push(
          ...allCommitments(meeting).filter(
            (record) => record.status === 'open' && !record.needsReconfirmation,
          ),
        );
      }
      result.commitments.sort(newestConfirmed);
      for (const choice of nextCall) {
        const meeting = meetings.find((item) => item.id === choice.meetingId);
        if (!meeting || !target.meetingIds.includes(meeting.id)) continue;
        if (choice.kind === 'question') {
          if (
            choice.seriesId === target.id &&
            choice.notesRevision === (meeting.notesRevision ?? 1) &&
            openQuestion(meeting, choice.lineNumber)
          )
            result.chosen.questions.push({
              meetingId: choice.meetingId,
              lineNumber: choice.lineNumber,
            });
        } else {
          const row = result.commitments.find(
            ({ id }) =>
              id.meetingId === choice.meetingId &&
              id.notesRevision === choice.notesRevision &&
              id.actionId === choice.actionId,
          );
          if (row) result.chosen.commitments.push(row.id);
        }
      }
      const place = (id: string) =>
        result.meetings.findIndex(({ meetingId }) => meetingId === id);
      result.changes = pairs
        .filter(({ seriesId: owner }) => owner === target.id)
        .map(({ id, sides }) => ({
          id,
          sides: sides
            .map((side) => {
              const same = result.meetings[place(side.meetingId)].items.filter(
                ({ section, text }) =>
                  section === side.section && text === side.words,
              );
              const item =
                same.length === 1
                  ? same[0]
                  : same.find(
                      ({ citation }) => citation.lineNumber === side.lineNumber,
                    );
              return {
                meetingId: side.meetingId,
                section: side.section,
                ...(item ? { item } : {}),
              };
            })
            .sort(
              (a, b) => place(b.meetingId) - place(a.meetingId),
            ) as SeriesLooseEnds['changes'][number]['sides'],
        }))
        .sort(
          (a, b) =>
            place(a.sides[1].meetingId) - place(b.sides[1].meetingId) ||
            place(a.sides[0].meetingId) - place(b.sides[0].meetingId),
        );
      return structuredClone(result);
    }
    case 'add_series_change': {
      failPair();
      const { seriesId, sides } = args as {
        seriesId: string;
        sides: LooseEndCitation[];
      };
      const target = seriesList.find((s) => s.id === seriesId);
      if (!target) throw 'That meeting series no longer exists.';
      if (
        sides.length !== 2 ||
        sides[0].meetingId === sides[1].meetingId ||
        !sides.every(({ meetingId }) => target.meetingIds.includes(meetingId))
      )
        throw 'Choose one entry from each of two meetings in this series.';
      const stored = sides.map((side) => {
        const meeting = meetings.find(({ id }) => id === side.meetingId)!;
        const item = extractMeetingLooseEnds(meeting).items.find(
          ({ citation }) =>
            citation.section === side.section &&
            citation.lineNumber === side.lineNumber &&
            citation.lineText === side.lineText,
        );
        if (!item)
          throw 'That entry changed since this page was read. Choose it again.';
        return {
          meetingId: side.meetingId,
          section: side.section,
          lineNumber: side.lineNumber,
          words: item.text,
        };
      });
      const id = `c${(++nextPair).toString(16).padStart(31, '0')}`;
      pairs.push({ id, seriesId, sides: stored });
      void emit('meeting-history:changed');
      return id;
    }
    case 'remove_series_change': {
      failPair();
      const { changeId } = args as { changeId: string };
      pairs = pairs.filter(({ id }) => id !== changeId);
      void emit('meeting-history:changed');
      return null;
    }
    case 'verify_meeting_series_sources': {
      function verify() {
        const { provenance } = args as { provenance: SeriesReadProvenance };
        const counterChanged = deletionCounter !== provenance.deletionCounter;
        const fail = (fallback: string) => {
          throw counterChanged
            ? SOURCE_UNVERIFIED_AFTER_DELETION_MESSAGE
            : fallback;
        };
        if (availability !== 'on')
          fail('Saved meetings are not available in this launch.');
        const target = seriesList.find((s) => s.id === provenance.seriesId);
        if (!target) fail('That series no longer exists.');
        const expectedIds = provenance.sources.map((s) => s.id);
        if (
          expectedIds.length !== target!.meetingIds.length ||
          expectedIds.some((id, i) => target!.meetingIds[i] !== id)
        ) {
          fail('That series changed. Open the series again.');
        }
        for (const source of provenance.sources) {
          const meeting = meetings.find((item) => item.id === source.id);
          if (!meeting) fail('That meeting is no longer saved.');
          if (meeting!.revision !== source.revision)
            fail('That meeting changed. Open the series again.');
        }
        return null;
      }
      if (!holdVerification) return verify();
      holdVerification = false;
      return new Promise<void>((resolve) => {
        releaseVerification = resolve;
      }).then(verify);
    }
    case 'confirm_meeting_commitment': {
      if (availability !== 'on')
        throw 'Saved meetings are not available in this launch.';
      const { input } = args as { input: ConfirmCommitmentInput };
      const meeting = meetings.find((item) => item.id === input.meetingId);
      if (!meeting) throw 'That meeting is no longer saved.';
      if (meeting.revision !== input.meetingRevision)
        throw 'This meeting changed. Reopen it and try again.';
      const currentNotesRevision = meeting.notesRevision ?? 1;
      if (currentNotesRevision !== input.notesRevision)
        throw 'The underlying meeting notes changed. Reopen the meeting and confirm again.';
      verifyCommitmentSourcesAndQuote(meeting, input.sources, input.quotedText);
      const correction = sanitizeCommitmentCorrection(input.correction);
      const existingList = meeting.commitments ?? [];
      const primaryNoteLine = input.sources.find(
        (s): s is Extract<CommitmentSourceRef, { kind: 'note' }> =>
          s.kind === 'note',
      )?.lineNumber;
      if (
        primaryNoteLine !== undefined &&
        existingList.some(
          (existing) =>
            existing.notesRevision === currentNotesRevision &&
            existing.sources.find(
              (s): s is Extract<CommitmentSourceRef, { kind: 'note' }> =>
                s.kind === 'note',
            )?.lineNumber === primaryNoteLine,
        )
      ) {
        throw 'That action item is already confirmed.';
      }
      const now = Date.now();
      const commitment: ConfirmedCommitment = {
        actionId: `a${(++nextAction).toString(16).padStart(31, '0')}`,
        notesRevision: currentNotesRevision,
        sources: structuredClone(input.sources),
        quotedText: input.quotedText,
        ...(correction.owner || correction.due || correction.text
          ? { correction }
          : {}),
        status: 'open',
        confirmedAtMs: now,
        updatedAtMs: now,
      };
      meeting.commitments = [...existingList, commitment];
      meeting.revision += 1;
      void emit('meeting-history:changed');
      return projectCommitmentRecord(meeting, commitment);
    }
    case 'keep_line_commitment': {
      if (availability !== 'on')
        throw 'Saved meetings are not available in this launch.';
      const { input } = args as { input: KeepLineCommitmentInput };
      const keep = () => keepLine(input);
      if (!holdKeep) return keep();
      holdKeep = false;
      return new Promise<void>((resolve) => {
        releaseKeep = resolve;
      }).then(keep);
    }
    case 'update_meeting_commitment': {
      if (availability !== 'on')
        throw 'Saved meetings are not available in this launch.';
      const { input } = args as { input: UpdateCommitmentInput };
      const meeting = meetings.find((item) => item.id === input.id.meetingId);
      if (!meeting) throw 'That meeting is no longer saved.';
      if (meeting.revision !== input.meetingRevision)
        throw 'This meeting changed. Reopen it and try again.';
      if (input.id.notesRevision === 0) {
        // As Rust does: the revision stays as it is.
        const item = linesKept(meeting).find(
          (item) => item.id === input.id.actionId,
        );
        if (!item) throw 'That confirmed commitment no longer exists.';
        if (findLine(meeting, item) === undefined) throw LINE_GONE;
        if (input.correction !== undefined) {
          const cleaned = sanitizeCommitmentCorrection(input.correction);
          if (!cleaned.owner) throw 'Type who this is for.';
          item.correction = cleaned;
        }
        if (input.status !== undefined) item.status = input.status;
        item.updatedAtMs = Math.max(Date.now(), item.madeAtMs);
        void emit('meeting-history:changed');
        return lineRecord(meeting, item);
      }
      const list = meeting.commitments ?? [];
      const idx = list.findIndex(
        (c) =>
          c.actionId === input.id.actionId &&
          c.notesRevision === input.id.notesRevision,
      );
      if (idx === -1) throw 'That commitment is no longer kept.';
      const target = list[idx];
      if (!isCommitmentFreshInStore(meeting, target))
        throw 'The underlying meeting notes changed. Confirm the updated action item instead.';
      const now = Math.max(Date.now(), target.confirmedAtMs);
      if (input.correction !== undefined) {
        const cleaned = sanitizeCommitmentCorrection(input.correction);
        if (cleaned.owner || cleaned.due || cleaned.text) {
          target.correction = cleaned;
        } else {
          delete target.correction;
        }
      }
      if (input.status !== undefined) {
        target.status = input.status;
        if (input.status === 'open') {
          delete target.closedAtMs;
        } else if (target.closedAtMs === undefined) {
          target.closedAtMs = now;
        }
      }
      target.updatedAtMs = now;
      meeting.revision += 1;
      void emit('meeting-history:changed');
      return projectCommitmentRecord(meeting, target);
    }
    case 'remove_meeting_commitment': {
      if (availability !== 'on')
        throw 'Saved meetings are not available in this launch.';
      const { id, meetingRevision } = args as {
        id: CommitmentId;
        meetingRevision: number;
      };
      const meeting = meetings.find((item) => item.id === id.meetingId);
      if (!meeting) throw 'That meeting is no longer saved.';
      if (meeting.revision !== meetingRevision)
        throw 'This meeting changed. Reopen it and try again.';
      if (id.notesRevision === 0) {
        const kept = linesKept(meeting);
        const at = kept.findIndex((item) => item.id === id.actionId);
        if (at === -1) throw 'That confirmed commitment no longer exists.';
        const [line] = kept.splice(at, 1);
        removedCommitment = { id, at, line };
        void emit('meeting-history:changed');
        return null;
      }
      const list = meeting.commitments ?? [];
      const idx = list.findIndex(
        (c) =>
          c.actionId === id.actionId && c.notesRevision === id.notesRevision,
      );
      if (idx === -1) throw 'That commitment is no longer kept.';
      const [note] = list.splice(idx, 1);
      removedCommitment = { id, at: idx, note };
      meeting.commitments = list;
      meeting.revision += 1;
      void emit('meeting-history:changed');
      return null;
    }
    case 'undo_remove_meeting_commitment': {
      const { id } = args as { id: CommitmentId };
      const answer = undoRemoval(id);
      if (answer.kind === 'restored') void emit('meeting-history:changed');
      return answer;
    }
    case 'list_meeting_commitments': {
      const filter: CommitmentFilter =
        (args as { filter?: CommitmentFilter | null }).filter ?? {};
      if (availability !== 'on') {
        const empty: CommitmentsListing = {
          availability,
          commitments: [],
          owners: [],
          deletionCounter,
        };
        return commitmentsReply(empty);
      }
      const ownerFilter = filter.owner?.trim() || null;
      const includeStale = Boolean(filter.includeStale);
      const ownersSet = new Set<string>();
      const records: CommitmentRecord[] = [];
      for (const meeting of meetings) {
        // As Rust does: one meeting asked for, one meeting read.
        if (filter.meetingId && meeting.id !== filter.meetingId) continue;
        const both = (meeting.commitments ?? [])
          .map((item) => projectCommitmentRecord(meeting, item))
          .concat(linesKept(meeting).map((item) => lineRecord(meeting, item)));
        for (const record of both) {
          if (!includeStale && record.needsReconfirmation) continue;
          if (record.correction.owner) ownersSet.add(record.correction.owner);
          if (filter.meetingId && record.id.meetingId !== filter.meetingId)
            continue;
          if (filter.status && record.status !== filter.status) continue;
          if (ownerFilter && record.correction.owner !== ownerFilter) continue;
          records.push(record);
        }
      }
      records.sort(newestConfirmed);
      const listing: CommitmentsListing = {
        availability: 'on',
        commitments: records,
        owners: [...ownersSet].sort((a, b) => (a < b ? -1 : a > b ? 1 : 0)),
        deletionCounter,
      };
      return commitmentsReply(listing);
    }
    case 'set_next_call_choice': {
      const { choice, on } = args as { choice: NextCallChoice; on: boolean };
      const write = () => {
        if (failNextChoice) {
          const problem = failNextChoice;
          failNextChoice = null;
          throw problem;
        }
        if (setNextCallChoice(choice, on)) {
          writeNextCall();
          void emit('meeting-history:changed');
        }
        return null;
      };
      if (!holdChoice) return write();
      if (holdChoice === 'answer') {
        holdChoice = false;
        const answer = write();
        return new Promise<null>((resolve) => {
          releaseChoice = () => resolve(answer);
        });
      }
      holdChoice = false;
      return new Promise<void>((resolve) => {
        releaseChoice = resolve;
      }).then(write);
    }
    case 'clear_next_call': {
      const { goneOnly } = args as { goneOnly: boolean };
      const clear = (): NextCallCleared => {
        if (failClears) throw 'That could not be saved. Try again.';
        if (availability !== 'on')
          throw 'Saved meetings are not available in this launch.';
        pruneNextCall();
        const before = nextCall.length;
        const gone = { ...NO_GONE };
        nextCall = goneOnly
          ? nextCall.filter((stored) => {
              const answer = resolveChoice(stored);
              if (typeof answer !== 'string') return true;
              // Its meeting may read again: the tick stays.
              if (answer === 'unavailable') return true;
              gone[answer] += 1;
              return false;
            })
          : [];
        const removed = before - nextCall.length;
        if (removed > 0) {
          writeNextCall();
          void emit('meeting-history:changed');
        }
        return { removed, gone };
      };
      if (!holdClears) return clear();
      return new Promise<void>((resolve) => {
        releaseClears = resolve;
      }).then(clear);
    }
    case 'list_next_call':
      return nextCallReply(() => {
        const rows: NextCallRow[] = [];
        const gone = { ...NO_GONE };
        if (availability !== 'on') return { availability, rows, gone };
        pruneNextCall();
        for (const stored of nextCall) {
          const answer = resolveChoice(stored);
          if (typeof answer === 'string') gone[answer] += 1;
          else rows.push(answer);
        }
        return structuredClone({ availability: 'on', rows, gone });
      });
  }
  throw new Error(`unknown history command ${name}`);
}

const SECTION_LABELS: Record<LooseEndSection, string> = {
  decisions: 'Decisions',
  openQuestions: 'Open at this meeting',
  actionItems: 'Action items',
};

function recognizeSectionHeading(
  line: string,
): { section: LooseEndSection | null; heading: string } | null {
  const match = /^ {0,3}(#{1,6})[ \t]+(.+?)\s*#*$/.exec(line);
  if (!match) return null;
  const heading = match[2].trim();
  if (!heading) return null;
  const normalized = heading
    .replace(/:+$/, '')
    .trim()
    .replace(/\s+/g, ' ')
    .toLowerCase();
  const section: LooseEndSection | null =
    normalized === 'decisions' || normalized === 'decision'
      ? 'decisions'
      : normalized === 'open questions' ||
          normalized === 'open question' ||
          normalized === 'questions'
        ? 'openQuestions'
        : normalized === 'action items' ||
            normalized === 'action item' ||
            normalized === 'actions'
          ? 'actionItems'
          : null;
  return { section, heading };
}

function extractMeetingLooseEnds(meeting: KeptMeeting): SeriesMeetingEntry {
  const effective = meeting.meetingNotesEdit ?? meeting.meetingNotes;
  const notesEdited = meeting.meetingNotesEdit !== undefined;
  if (!effective || !effective.trim()) {
    return {
      meetingId: meeting.id,
      title: meeting.title,
      revision: meeting.revision,
      startedAtMs: meeting.startedAtMs,
      archived: Boolean(meeting.archived),
      hasEffectiveNotes: false,
      notesEdited,
      items: [],
      openNotesFallback: true,
      missingReason:
        'No kept meeting notes were saved for this meeting. Open notes to review it.',
    };
  }

  let current: { section: LooseEndSection; heading: string } | null = null;
  let sawHeading = false;
  let ambiguous = false;
  let inFence: string | null = null;
  const items: LooseEndItem[] = [];
  const rawLines = effective.split('\n');

  for (let i = 0; i < rawLines.length; i++) {
    const lineNumber = i + 1;
    const line = rawLines[i].replace(/\r$/, '');
    const trimmed = line.trim();

    const fence = /^ {0,3}(`{3,}|~{3,})/.exec(line);
    if (inFence) {
      if (fence && fence[1][0] === inFence) inFence = null;
      continue;
    }
    if (fence) {
      if (current) ambiguous = true;
      inFence = fence[1][0];
      continue;
    }

    const heading = recognizeSectionHeading(line);
    if (heading) {
      if (heading.section) {
        sawHeading = true;
        current = { section: heading.section, heading: heading.heading };
      } else {
        current = null;
      }
      continue;
    }

    if (!current) continue;
    const lowerTrimmed = trimmed.replace(/\.+$/, '').toLowerCase();
    if (!trimmed || lowerTrimmed === 'none stated' || lowerTrimmed === 'none') {
      continue;
    }

    const bullet = /^ {0,3}(?:[-*+] |\d+[.)] )(.*)$/.exec(line);
    if (bullet) {
      const text = bullet[1].trimEnd();
      if (!text.trim()) {
        ambiguous = true;
        continue;
      }
      items.push({
        section: current.section,
        sectionLabel: SECTION_LABELS[current.section],
        text,
        citation: {
          meetingId: meeting.id,
          revision: meeting.revision,
          sourceKind: 'note',
          section: current.section,
          sectionHeading: current.heading,
          lineNumber,
          lineText: line,
        },
      });
    } else {
      ambiguous = true;
    }
  }

  const missingReason =
    items.length === 0
      ? !sawHeading
        ? 'No recognized Decisions, Open questions, or Action items sections were found in the kept notes. Open notes to review it.'
        : 'No extractable items were found under Decisions, Open questions, or Action items. Open notes to review it.'
      : undefined;

  return {
    meetingId: meeting.id,
    title: meeting.title,
    revision: meeting.revision,
    startedAtMs: meeting.startedAtMs,
    archived: Boolean(meeting.archived),
    hasEffectiveNotes: true,
    notesEdited,
    items,
    openNotesFallback: items.length === 0 || ambiguous,
    ...(missingReason ? { missingReason } : {}),
  };
}

/** Every commitment of one meeting, from notes and from marked lines. */
function allCommitments(meeting: KeptMeeting): CommitmentRecord[] {
  return (meeting.commitments ?? [])
    .map((item) => projectCommitmentRecord(meeting, item))
    .concat(linesKept(meeting).map((item) => lineRecord(meeting, item)));
}

/** Rust's order of commitments: newest meeting first, then newest confirmed. */
const newestConfirmed = (a: CommitmentRecord, b: CommitmentRecord) =>
  b.meetingStartedAtMs - a.meetingStartedAtMs ||
  b.confirmedAtMs - a.confirmedAtMs ||
  (a.id.actionId < b.id.actionId ? -1 : 1);

/** The open question at that line of the meeting's kept notes, as they are. */
function openQuestion(meeting: KeptMeeting, lineNumber: number) {
  return extractMeetingLooseEnds(meeting).items.find(
    (item) =>
      item.section === 'openQuestions' &&
      item.citation.lineNumber === lineNumber,
  );
}

/** The row a stored choice leads to, built from the meeting as it is now, or
 * the reason it has none. By Rust's rules, in Rust's order. */
function resolveChoice(stored: StoredChoice): NextCallRow | keyof NextCallGone {
  const meeting = meetings.find((item) => item.id === stored.meetingId);
  if (!meeting || unreadableMeetings.has(meeting.id)) return 'unavailable';
  const series = stored.seriesId
    ? seriesList.find(({ id }) => id === stored.seriesId)
    : undefined;
  if (stored.seriesId && !series?.meetingIds.includes(meeting.id))
    return 'unavailable';
  if (stored.kind === 'question') {
    if ((meeting.notesRevision ?? 1) !== stored.notesRevision)
      return 'notesChanged';
    const item = openQuestion(meeting, stored.lineNumber);
    if (!item) return 'notesChanged';
    return {
      kind: 'question',
      seriesId: series!.id,
      seriesName: series!.name,
      meetingTitle: meeting.title,
      meetingStartedAtMs: meeting.startedAtMs,
      item,
    };
  }
  const record = allCommitments(meeting).find(
    ({ id }) =>
      id.notesRevision === stored.notesRevision &&
      id.actionId === stored.actionId,
  );
  if (!record) return 'removed';
  if (record.status !== 'open') return 'closed';
  if (record.needsReconfirmation)
    return stored.notesRevision === 0 ? 'lineChanged' : 'notesChanged';
  return {
    kind: 'commitment',
    record,
    ...(series ? { seriesId: series.id, seriesName: series.name } : {}),
  };
}

const NEXT_CALL_STALE = 'That changed since this page was read.';

/** Rust's `set_next_call_choice`: its checks, in its order, with its words.
 * Returns whether the stored list changed. */
function setNextCallChoice(choice: NextCallChoice, on: boolean): boolean {
  if (availability !== 'on')
    throw 'Saved meetings are not available in this launch.';
  pruneNextCall();
  const before = JSON.stringify(nextCall);
  const meetingId =
    choice.kind === 'question' ? choice.meetingId : choice.id.meetingId;
  if (!on) {
    nextCall = nextCall.filter((stored) =>
      choice.kind === 'question'
        ? !(
            stored.kind === 'question' &&
            stored.seriesId === choice.seriesId &&
            stored.meetingId === choice.meetingId &&
            stored.lineNumber === choice.lineNumber
          )
        : !(
            stored.kind === 'commitment' &&
            stored.meetingId === choice.id.meetingId &&
            stored.notesRevision === choice.id.notesRevision &&
            stored.actionId === choice.id.actionId
          ),
    );
    return JSON.stringify(nextCall) !== before;
  }
  const meeting = meetings.find((item) => item.id === meetingId);
  if (
    !meeting ||
    (choice.seriesId &&
      !seriesList
        .find(({ id }) => id === choice.seriesId)
        ?.meetingIds.includes(meetingId))
  )
    throw NEXT_CALL_STALE;
  if (unreadableMeetings.has(meeting.id))
    throw 'That meeting could not be read.';
  let stored: StoredChoice;
  if (choice.kind === 'question') {
    if (
      meeting.revision !== choice.meetingRevision ||
      !openQuestion(meeting, choice.lineNumber)
    )
      throw NEXT_CALL_STALE;
    const current = meeting.notesRevision ?? 1;
    // The same line ticked under earlier notes leads nowhere now.
    nextCall = nextCall.filter(
      (other) =>
        !(
          other.kind === 'question' &&
          other.seriesId === choice.seriesId &&
          other.meetingId === choice.meetingId &&
          other.lineNumber === choice.lineNumber &&
          other.notesRevision !== current
        ),
    );
    stored = {
      kind: 'question',
      seriesId: choice.seriesId,
      meetingId,
      notesRevision: current,
      lineNumber: choice.lineNumber,
    };
  } else {
    const record = allCommitments(meeting).find(
      ({ id }) =>
        id.notesRevision === choice.id.notesRevision &&
        id.actionId === choice.id.actionId,
    );
    if (!record || record.status !== 'open' || record.needsReconfirmation)
      throw NEXT_CALL_STALE;
    stored = {
      kind: 'commitment',
      meetingId,
      notesRevision: choice.id.notesRevision,
      actionId: choice.id.actionId,
      ...(choice.seriesId ? { seriesId: choice.seriesId } : {}),
    };
  }
  const same = (other: StoredChoice) =>
    other.kind === 'question' || stored.kind === 'question'
      ? JSON.stringify(other) === JSON.stringify(stored)
      : other.meetingId === stored.meetingId &&
        other.notesRevision === stored.notesRevision &&
        other.actionId === stored.actionId;
  if (!nextCall.some(same)) {
    if (nextCall.length >= MAX_NEXT_CALL)
      throw 'The list for your next call is full. Untick something first.';
    nextCall.push(stored);
  }
  return JSON.stringify(nextCall) !== before;
}

const LINE_GONE =
  'This commitment was made from a line that is no longer in this transcript as you marked it. It can only be removed.';

/** Where the line is now, by Rust's rule: at the stored place, or else the
 * only line with its time and words. Never a likely echo, never a guess. */
function findLine(meeting: KeptMeeting, item: LineCommitment) {
  const same = (line: KeptMeeting['transcript'][number] | undefined) =>
    !!line && !line.echo && line.atMs === item.atMs && line.text === item.words;
  if (same(meeting.transcript[item.line])) return item.line;
  const found = meeting.transcript.flatMap((line, index) =>
    same(line) ? [index] : [],
  );
  return found.length === 1 ? found[0] : undefined;
}

function lineRecord(
  meeting: KeptMeeting,
  item: LineCommitment,
): CommitmentRecord {
  const lineIndex = findLine(meeting, item);
  const line = lineIndex === undefined ? null : meeting.transcript[lineIndex];
  return {
    id: { meetingId: meeting.id, notesRevision: 0, actionId: item.id },
    meetingTitle: meeting.title,
    meetingRevision: meeting.revision,
    meetingStartedAtMs: meeting.startedAtMs,
    meetingArchived: Boolean(meeting.archived),
    sources: line
      ? [
          {
            kind: 'transcript',
            lineIndex: lineIndex!,
            atMs: line.atMs,
            text: line.text,
          },
        ]
      : [],
    quotedText: line?.text ?? '',
    correction: structuredClone(item.correction),
    status: item.status,
    confirmedAtMs: item.madeAtMs,
    updatedAtMs: item.updatedAtMs,
    ...(item.status === 'closed' ? { closedAtMs: item.updatedAtMs } : {}),
    needsReconfirmation: !line,
  };
}

/** Rust's checks, in Rust's order and with Rust's words. */
function keepLine(
  input: KeepLineCommitmentInput,
  quiet = false,
): CommitmentRecord {
  if (nextKeepFailure) {
    const problem = nextKeepFailure;
    nextKeepFailure = null;
    throw problem;
  }
  const meeting = meetings.find((item) => item.id === input.meetingId);
  if (!meeting) throw 'That meeting is no longer saved.';
  const correction = sanitizeCommitmentCorrection(input.correction);
  if (!correction.owner) throw 'Type who this is for.';
  const line = meeting.transcript[input.lineIndex];
  if (
    !line?.marked ||
    line.echo ||
    line.atMs !== input.atMs ||
    line.text !== input.text ||
    !line.text.trim()
  )
    throw 'That line changed since this page was read. Open the meeting again.';
  const kept = linesKept(meeting);
  if (kept.some((item) => findLine(meeting, item) === input.lineIndex))
    throw 'That action item is already confirmed for this revision of the meeting notes.';
  if (kept.some((item) => item.atMs === line.atMs && item.words === line.text))
    throw 'This meeting already has a commitment made from a line with the same time and words. Remove that one to keep this line.';
  if ((meeting.commitments ?? []).length + kept.length >= 200)
    throw 'You can confirm up to 200 commitments per meeting. Remove one to confirm another.';
  const now = Date.now();
  const item: LineCommitment = {
    id: (++next).toString(16).padStart(32, '0'),
    atMs: line.atMs,
    line: input.lineIndex,
    words: line.text,
    correction,
    status: 'open',
    madeAtMs: now,
    updatedAtMs: now,
  };
  lineCommitments.set(meeting.id, [...kept, item]);
  if (!quiet) void emit('meeting-history:changed');
  return lineRecord(meeting, item);
}

/** Rust's `undo_remove_commitment`: its checks, in its order, with its words.
 * The page sends only the ID; what goes back is what the removal took. */
function undoRemoval(id: CommitmentId): CommitmentUndo {
  const held = removedCommitment;
  const same =
    held &&
    held.id.meetingId === id.meetingId &&
    held.id.notesRevision === id.notesRevision &&
    held.id.actionId === id.actionId;
  if (!same)
    return {
      kind: 'ended',
      message: 'That removal can no longer be undone.',
    };
  if (availability !== 'on')
    throw 'Saved meetings are not available in this launch.';
  const end = (message: string): CommitmentUndo => {
    removedCommitment = null;
    return { kind: 'ended', message };
  };
  const meeting = meetings.find((item) => item.id === id.meetingId);
  if (!meeting) return end('That meeting is no longer saved.');
  if (unreadableMeetings.has(meeting.id))
    throw 'That meeting could not be read.';
  const notes = (meeting.commitments ??= []);
  const lines = linesKept(meeting);
  const there =
    'line' in held
      ? lines.some((item) => item.id === id.actionId)
      : notes.some((item) => item.actionId === id.actionId);
  if (there)
    return end('That commitment is already there. Nothing was changed.');
  const noteLine = (item: ConfirmedCommitment) =>
    item.sources.find((source) => source.kind === 'note')?.lineNumber;
  const taken =
    'line' in held
      ? lines.some(
          (item) =>
            item.atMs === held.line.atMs && item.words === held.line.words,
        )
      : notes.some(
          (item) =>
            item.notesRevision === held.note.notesRevision &&
            noteLine(item) === noteLine(held.note),
        );
  if (taken)
    return end('That line has another commitment now, so nothing was changed.');
  if (notes.length + lines.length >= 200)
    return end(
      'This meeting already has 200 commitments, so nothing was changed.',
    );
  removedCommitment = null;
  if ('line' in held) {
    const back = [...lines];
    back.splice(held.at, 0, held.line);
    lineCommitments.set(meeting.id, back);
    return { kind: 'restored', record: lineRecord(meeting, held.line) };
  }
  notes.splice(held.at, 0, held.note);
  meeting.revision += 1;
  return {
    kind: 'restored',
    record: projectCommitmentRecord(meeting, held.note),
  };
}

function sanitizeCommitmentCorrection(
  raw?: CommitmentCorrection,
): CommitmentCorrection {
  const out: CommitmentCorrection = {};
  if (!raw) return out;
  const owner = raw.owner?.trim() ?? '';
  const due = raw.due?.trim() ?? '';
  const text = raw.text?.trim() ?? '';
  if (owner.length > 80 || due.length > 80 || text.length > 1000) {
    throw 'One of the commitment fields is too long or contains unsupported characters.';
  }
  if (owner) out.owner = owner;
  if (due) out.due = due;
  if (text) out.text = text;
  return out;
}

function verifyCommitmentSourcesAndQuote(
  meeting: KeptMeeting,
  sources: CommitmentSourceRef[],
  quotedText: string,
) {
  if (!Array.isArray(sources) || sources.length === 0 || sources.length > 8) {
    throw 'That action item could not be verified against the kept meeting notes.';
  }
  if (!quotedText.trim() || quotedText.length > 1000) {
    throw 'One of the commitment fields is too long or contains unsupported characters.';
  }
  const noteRefs: Extract<CommitmentSourceRef, { kind: 'note' }>[] = [];
  for (const source of sources) {
    if (source.kind === 'note') {
      noteRefs.push(source);
    } else {
      const line = meeting.transcript[source.lineIndex];
      if (!line || line.atMs !== source.atMs || line.text !== source.text) {
        throw 'That action item could not be verified against the kept meeting notes.';
      }
    }
  }
  if (noteRefs.length === 0) {
    throw 'That action item could not be verified against the kept meeting notes.';
  }
  const extracted = extractMeetingLooseEnds(meeting);
  const actionItems = extracted.items.filter(
    (item) => item.section === 'actionItems',
  );
  let primaryText: string | null = null;
  for (const ref of noteRefs) {
    const matched = actionItems.find(
      (item) =>
        item.citation.lineNumber === ref.lineNumber &&
        item.citation.sectionHeading === ref.sectionHeading &&
        item.citation.lineText === ref.lineText,
    );
    if (!matched) {
      throw 'That action item could not be verified against the kept meeting notes.';
    }
    if (primaryText === null) primaryText = matched.text;
  }
  if (primaryText !== quotedText) {
    throw 'That action item could not be verified against the kept meeting notes.';
  }
}

function isCommitmentFreshInStore(
  meeting: KeptMeeting,
  commitment: ConfirmedCommitment,
): boolean {
  if (commitment.notesRevision !== (meeting.notesRevision ?? 1)) return false;
  try {
    verifyCommitmentSourcesAndQuote(
      meeting,
      commitment.sources,
      commitment.quotedText,
    );
    return true;
  } catch {
    return false;
  }
}

function projectCommitmentRecord(
  meeting: KeptMeeting,
  commitment: ConfirmedCommitment,
): CommitmentRecord {
  return {
    id: {
      meetingId: meeting.id,
      notesRevision: commitment.notesRevision,
      actionId: commitment.actionId,
    },
    meetingTitle: meeting.title,
    meetingRevision: meeting.revision,
    meetingStartedAtMs: meeting.startedAtMs,
    meetingArchived: Boolean(meeting.archived),
    sources: structuredClone(commitment.sources),
    quotedText: commitment.quotedText,
    correction: structuredClone(commitment.correction ?? {}),
    status: commitment.status as CommitmentStatus,
    confirmedAtMs: commitment.confirmedAtMs,
    updatedAtMs: commitment.updatedAtMs,
    ...(commitment.closedAtMs !== undefined
      ? { closedAtMs: commitment.closedAtMs }
      : {}),
    needsReconfirmation: !isCommitmentFreshInStore(meeting, commitment),
  };
}

declare global {
  interface Window {
    historyTest: {
      calls: typeof calls;
      meetings: () => KeptMeeting[];
      /** The newest meeting's notes, as if edited in Meetings. */
      editNotes: (notes: string) => void;
      /** The newest meeting's lines and revision change elsewhere. */
      dropFirstLine: () => void;
      folders: () => string[];
      exports: () => string[];
      add: (meeting: Omit<KeptMeeting, 'id' | 'revision'>) => string;
      setAvailability: (value: HistoryAvailability) => void;
      /** Meetings for AI apps as the fictional settings file holds it,
       * changed as another launch would: this page is not told. */
      setAiApps: (change: {
        on?: boolean;
        fixed?: 'labRun' | 'newerSettings' | 'noFolder' | null;
        executable?: string | null;
        unreadable?: boolean;
      }) => void;
      /** Offer a fictional unsaved meeting, as a launch after a crash. */
      setRecovery: (
        meeting: Omit<KeptMeeting, 'id' | 'revision'> | null,
      ) => void;
      setAfterSessionKeep: (value: AfterSessionKeep) => void;
      setUnreadable: (count: number) => void;
      failNext: (message: string) => void;
      setUnsaved: (value: typeof unsaved) => void;
      failNextPosition: (message: string) => void;
      /** Refuses the next pair to be kept or removed. */
      failNextPair: (message: string) => void;
      reopen: (id: string) => Promise<void>;
      setAudioAttachFails: (fails: boolean) => void;
      holdNextVerification: () => void;
      verificationHeld: () => boolean;
      releaseVerification: () => void;
      /** The next read of a saved meeting waits. With `late` it answers with
       * the meeting as it is when released, as a slow read would. */
      holdNextOpen: (late?: boolean) => void;
      /** The next call of this command waits to be written until released. */
      holdNextWrite: (command: string) => void;
      writeHeld: () => boolean;
      releaseWrite: () => void;
      /** Every commitment stored in this meeting, as the file holds them. */
      storedCommitments: (title: string) => unknown;
      /** The next commitment kept from a line waits to be written. */
      holdNextKeep: () => void;
      keepHeld: () => boolean;
      releaseKeep: () => void;
      failNextKeep: (message: string) => void;
      /** Keeps a marked line as another window would: this page is not told. */
      keepLineElsewhere: (title: string, index: number, owner: string) => void;
      /** Whether reads of the commitments fail. */
      failCommitments: (fail: boolean) => void;
      /** Changes a saved line as an update of the meeting would, and says
       * so to the page unless `quiet`. */
      changeLine: (
        title: string,
        index: number,
        change: Partial<KeptMeeting['transcript'][number]>,
        quiet?: boolean,
      ) => Promise<void>;
      /** Puts a line above `index`, as a restored echo would. */
      insertLine: (
        title: string,
        index: number,
        line: KeptMeeting['transcript'][number],
      ) => Promise<void>;
      /** Fills a meeting up to the limit with commitments from notes. */
      fillCommitments: (title: string, count: number) => void;
      /** The stored commitments made from lines, without the lines' words. */
      lineCommitments: (title: string) => Omit<LineCommitment, 'words'>[];
      holdNextCommitments: () => void;
      commitmentsHeld: () => boolean;
      releaseCommitments: () => void;
      holdNextListing: () => void;
      listingHeld: () => boolean;
      releaseListing: () => void;
      openHeld: () => boolean;
      releaseOpen: () => void;
      holdNextEdit: () => void;
      holdNextEditResponse: () => void;
      releaseEdit: () => void;
      cancelNextExport: () => void;
      series: () => MeetingSeries[];
      /** Deletes as another window would. With `quiet` this page is not told. */
      deleteExternal: (id: string, quiet?: boolean) => Promise<void>;
      /** What is stored for the next call: IDs and numbers. */
      nextCall: () => StoredChoice[];
      /** Fills the stored list with choices that lead to no row. */
      fillNextCall: (count: number) => void;
      /** The next read of the checklist's rows waits. Its answer is what was
       * stored when it began, or when it is released if `late`. */
      holdNextCall: (late?: boolean) => void;
      /** Every read of the checklist's rows waits until released. */
      holdNextCalls: () => void;
      nextCallHeld: () => boolean;
      releaseNextCall: () => void;
      /** Every `clear_next_call` waits until released. */
      holdClears: (hold: boolean) => void;
      clearHeld: () => boolean;
      /** Whether `clear_next_call` fails. */
      failClears: (fail: boolean) => void;
      /** The next tick or untick is refused with these words. */
      failNextChoice: (message: string) => void;
      /** The next tick or untick waits to be written, or with `answer` is
       * written and announced at once and only its answer waits. */
      holdNextChoice: (answer?: boolean) => void;
      choiceHeld: () => boolean;
      releaseChoice: () => void;
      /** A meeting's file is there and cannot be read, or can again. This
       * page is not told. */
      setMeetingUnreadable: (title: string, unreadable: boolean) => void;
    };
  }
}

window.historyTest = {
  calls,
  setAiApps: ({ on, fixed, executable, unreadable }) => {
    if (on !== undefined) aiApps.on = on;
    if (unreadable !== undefined) aiApps.unreadable = unreadable;
    if (fixed !== undefined) aiApps.fixed = fixed ?? undefined;
    if (executable !== undefined) aiApps.executable = executable ?? undefined;
  },
  reopen: emitOpenMeeting,
  setAudioAttachFails: (fails) => {
    audioAttachFails = fails;
  },
  holdNextVerification: () => {
    holdVerification = true;
  },
  verificationHeld: () => Boolean(releaseVerification),
  releaseVerification: () => {
    releaseVerification?.();
    releaseVerification = undefined;
  },
  holdNextOpen: (late = false) => {
    holdOpen = true;
    holdOpenLate = late;
  },
  holdNextWrite: (name) => {
    holdWrite = name;
  },
  writeHeld: () => !!releaseWrite,
  releaseWrite: () => {
    releaseWrite?.();
    releaseWrite = undefined;
  },
  storedCommitments: (title) => {
    const meeting = meetings.find((item) => item.title === title)!;
    return structuredClone([meeting.commitments ?? [], linesKept(meeting)]);
  },
  holdNextKeep: () => {
    holdKeep = true;
  },
  keepHeld: () => !!releaseKeep,
  releaseKeep: () => {
    releaseKeep?.();
    releaseKeep = undefined;
  },
  failNextKeep: (message) => {
    nextKeepFailure = message;
  },
  keepLineElsewhere: (title, index, owner) => {
    const meeting = meetings.find((item) => item.title === title)!;
    const { atMs, text } = meeting.transcript[index];
    keepLine(
      {
        meetingId: meeting.id,
        lineIndex: index,
        atMs,
        text,
        correction: { owner },
      },
      true,
    );
  },
  failCommitments: (fail) => {
    failCommitments = fail;
  },
  changeLine: async (title, index, change, quiet) => {
    const meeting = meetings.find((item) => item.title === title)!;
    Object.assign(meeting.transcript[index], change);
    meeting.revision += 1;
    if (!quiet) await emit('meeting-history:changed');
  },
  insertLine: async (title, index, line) => {
    const meeting = meetings.find((item) => item.title === title)!;
    meeting.transcript.splice(index, 0, line);
    meeting.revision += 1;
    await emit('meeting-history:changed');
  },
  fillCommitments: (title, count) => {
    const meeting = meetings.find((item) => item.title === title)!;
    meeting.commitments = Array.from({ length: count }, (_, index) => ({
      actionId: `filled-${index}`,
      notesRevision: 99,
      sources: [],
      quotedText: `Fictional filler ${index}`,
      status: 'closed' as const,
      confirmedAtMs: 1,
      updatedAtMs: 1,
    }));
  },
  lineCommitments: (title) =>
    linesKept(meetings.find((item) => item.title === title)!).map(
      ({ words: _words, ...rest }) => structuredClone(rest),
    ),
  holdNextCommitments: () => {
    holdCommitments = true;
  },
  commitmentsHeld: () => !!releaseCommitments,
  releaseCommitments: () => {
    releaseCommitments?.();
    releaseCommitments = undefined;
  },
  holdNextListing: () => {
    holdListing = true;
  },
  listingHeld: () => !!releaseListing,
  releaseListing: () => {
    releaseListing?.();
    releaseListing = undefined;
  },
  openHeld: () => openHeld,
  releaseOpen: () => {
    const release = releaseOpen;
    releaseOpen = null;
    release?.();
  },
  holdNextEditResponse: () => {
    holdEditResponse = true;
  },
  holdNextEdit: () => {
    holdEdit = true;
  },
  releaseEdit: () => {
    const release = releaseEdit;
    releaseEdit = null;
    release?.();
  },
  meetings: () => structuredClone(meetings),
  dropFirstLine: () => {
    meetings[0].transcript.shift();
    meetings[0].revision += 1;
  },
  editNotes: (notes) => {
    meetings[0].notes = notes;
    meetings[0].revision += 1;
  },
  folders: () => [...folders],
  exports: () => [...exported],
  add: (meeting) => {
    const id = (++next).toString(16).padStart(32, '0');
    if (
      meeting.folder &&
      !folders.some((f) => f.toLowerCase() === meeting.folder!.toLowerCase())
    ) {
      folders.push(meeting.folder);
    }
    meetings.push({ ...meeting, id, revision: 1 });
    meetings.sort((a, b) => b.startedAtMs - a.startedAtMs);
    return id;
  },
  setAvailability: (value) => {
    availability = value;
  },
  setRecovery: (meeting) => {
    recovery = meeting;
  },
  setAfterSessionKeep: (value) => {
    afterSessionKeep = value;
  },
  setUnreadable: (count) => {
    unreadable = count;
  },
  setUnsaved: (value) => {
    unsaved = value;
  },
  failNext: (message) => {
    failNext = message;
  },
  failNextPosition: (message) => {
    nextPositionFailure = message;
  },
  failNextPair: (message) => {
    nextPairFailure = message;
  },
  cancelNextExport: () => {
    cancelNextExport = true;
  },
  series: () => structuredClone(seriesList),
  deleteExternal: async (id: string, quiet = false) => {
    meetings = meetings.filter((item) => item.id !== id);
    deletionCounter += 1;
    seriesList = seriesList
      .map((s) => ({
        ...s,
        meetingIds: s.meetingIds.filter((mid) => mid !== id),
      }))
      .filter((s) => s.meetingIds.length >= 2);
    dropUnlinkedPairs();
    pruneNextCall();
    if (!quiet) await emit('meeting-history:changed');
  },
  nextCall: () => structuredClone(nextCall),
  fillNextCall: (count) => {
    const [meeting] = meetings;
    nextCall = Array.from({ length: count }, (_, index) => ({
      kind: 'commitment' as const,
      meetingId: meeting.id,
      notesRevision: 1,
      actionId: index.toString(16).padStart(32, 'f'),
    }));
    writeNextCall();
  },
  holdNextCall: (late) => {
    holdNextCallRead = late ? 'late' : true;
  },
  nextCallHeld: () => !!releaseNextCallRead,
  holdNextCalls: () => {
    holdNextCallReads = true;
  },
  releaseNextCall: () => {
    holdNextCallReads = false;
    releaseNextCallRead?.();
    releaseNextCallRead = undefined;
  },
  holdClears: (hold) => {
    holdClears = hold;
    if (!hold) {
      releaseClears?.();
      releaseClears = undefined;
    }
  },
  clearHeld: () => !!releaseClears,
  failClears: (fail) => {
    failClears = fail;
  },
  failNextChoice: (message) => {
    failNextChoice = message;
  },
  holdNextChoice: (answer) => {
    holdChoice = answer ? 'answer' : true;
  },
  choiceHeld: () => !!releaseChoice,
  releaseChoice: () => {
    releaseChoice?.();
    releaseChoice = undefined;
  },
  setMeetingUnreadable: (title, unreadable) => {
    const { id } = meetings.find((item) => item.title === title)!;
    if (unreadable) unreadableMeetings.add(id);
    else unreadableMeetings.delete(id);
  },
};

for (const { title, index, owner } of preloaded.standInLineCommitments ?? [])
  window.historyTest.keepLineElsewhere(title, index, owner);
pruneNextCall();
