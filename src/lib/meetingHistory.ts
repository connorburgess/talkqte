import { invoke } from '@tauri-apps/api/core';
import { desktop } from './bridge';
import type { MicrophoneBackend } from './microphone';
import type { CueOutcomes } from './processing';
import { clockTime, type ExportSelection } from './types';

/** Whether kept meetings can be used in this launch. */
export type HistoryAvailability = 'on' | 'labRun' | 'unavailable' | 'newer';

export type AfterSessionKeep = 'auto' | 'ask' | 'off';

export const MEETING_SAVE_GUIDANCE =
  'Save automatically keeps new meetings with content. Ask each time offers Keep meeting and can write an unencrypted recovery file. Don’t save skips routine saves and periodic recovery files. Even with Don’t save or Ask each time, you can still save with End and save or Stop & save. On macOS, leaving “Call ended” or “No final transcript lines” unanswered can also trigger a save. If you resume a saved meeting, Stop updates the original unless it was deleted.';

const RESUMED =
  'Resuming a saved meeting updates it when the session ends, unless it was deleted.';

/** Settings shows only the chosen one. Each is the whole of what that choice
 * stores: `handle_live_session_ended` and `checkpoint_live_session` in
 * src-tauri/src/meeting_history_commands.rs. */
export const AFTER_SESSION_HELP: Record<AfterSessionKeep, string> = {
  auto: `Saves each new meeting that has transcript lines or notes. An unencrypted recovery copy is written during the session. ${RESUMED}`,
  ask: `Asks whether to keep each new meeting. An unencrypted recovery copy is written during the session and can stay after it. End and save or Stop & save saves without asking. So can leaving “Call ended” or “No final transcript lines” unanswered on macOS. ${RESUMED}`,
  off: `Saves no new meetings and writes no recovery copy during the session. You can still save with End and save or Stop & save. Leaving “Call ended” or “No final transcript lines” unanswered on macOS can also save. ${RESUMED}`,
};

export type MeetingSources = 'microphone' | 'application' | 'both';

export interface KeptSummary {
  id: string;
  title: string;
  revision: number;
  /** When the meeting started, milliseconds since 1970 (UTC). */
  startedAtMs: number;
  durationMs: number;
  sources: MeetingSources;
  hasMeetingNotes: boolean;
  /** Nonblank user notes or kept model notes; never transcript/cues. */
  hasNotes: boolean;
  folder?: string;
  archived?: boolean;
  /** The person lets AI apps on this computer read it; absent while not. */
  sharedWithAiApps?: boolean;
}

export interface KeptLine {
  atMs: number;
  /** Optional local playback end; not part of model or export text. */
  endMs?: number;
  /** Where the line was heard, in a meeting with both sources. */
  label?: 'you' | 'them';
  /** Marked during the meeting as a likely echo of the application. */
  echo?: boolean;
  /** The person marked this line. Shown in Meetings only. */
  marked?: boolean;
  /** 0-based diarized remote speaker ID when distinct speakers were identified. */
  speakerId?: number;
  text: string;
}

export interface KeptCue {
  atMs: number;
  kind: string;
  question: string;
  evidence: string;
}

/** Text read from a shared screen: other people's words, so never markup. */
export interface KeptScreen {
  id: string;
  atMs: number;
  text: string;
  /** Its size, if the meeting holds a picture of it. Nothing takes one yet. */
  picture?: { width: number; height: number; bytes: number };
}

/** The current meeting's: this session's, on its own clock, and those of the
 * parts it continues, on the whole meeting's. */
export interface SessionScreens {
  screens: KeptScreen[];
  earlier: KeptScreen[];
}

export interface KeptMeeting {
  /** Oldest first. Absent without any. */
  screens?: KeptScreen[];
  /** The file also holds some that are damaged or over the bounds. */
  screensSkipped?: boolean;
  /** Absent for older saved meetings; never infer quiet from absence. */
  cueOutcomes?: CueOutcomes;
  id: string;
  title: string;
  revision: number;
  folder?: string;
  startedAtMs: number;
  durationMs: number;
  sources: MeetingSources;
  /** Only when the person chose to keep it. */
  application?: string;
  transcribedBy?: string;
  /** The fixed sentence saying the session stopped and saved itself. */
  endedAutomatically?: string;
  /** Which microphone backend the session opened with; absent in older meetings. */
  microphone?: MicrophoneBackend;
  transcript: KeptLine[];
  speakerNames?: Record<number, string>;
  /** Speakers marked as the same person as another (ID -> the ID it joins). */
  speakerMerges?: Record<number, number>;
  notes: string;
  /** Focus lines set for the meeting; absent in older meetings. */
  focus?: string[];
  cues: KeptCue[];
  meetingNotes?: string;
  /** Local override; meetingNotes retains the original kept text. */
  meetingNotesEdit?: string;
  transcriptCut?: boolean;
  /** Where a resumed meeting was not transcribed, oldest first. */
  gaps?: KeptGap[];
  meetingNotesGeneration?: {
    provider: string;
    model: string;
    sourceRevision: number;
    checkedMarkdown: string;
    personEdited: boolean;
  };
  archived?: boolean;
  /** The person lets AI apps on this computer read it; absent while not. */
  sharedWithAiApps?: boolean;
  /** Questions sent from Ask during the session; absent in older meetings. */
  questionsAsked?: number;
  /** Advances when effective kept meeting notes change; absent in older meetings (defaults to 1). */
  notesRevision?: number;
  /** Confirmed commitments stored directly inside this kept meeting's record. */
  commitments?: ConfirmedCommitment[];
}

/** The kept meeting's Ask count as one quiet phrase, or null when unknown. */
export function questionsAskedText(meeting: {
  questionsAsked?: unknown;
}): string | null {
  const count = meeting.questionsAsked;
  if (typeof count !== 'number' || !Number.isInteger(count) || count < 0) {
    return null;
  }
  if (count === 0) return 'No questions asked in Ask';
  return `${count} ${count === 1 ? 'question' : 'questions'} asked in Ask`;
}

/** A stretch of a resumed meeting that was not transcribed. */
export interface KeptGap {
  atMs: number;
  untilMs: number;
  reason?: string;
}

/** The marker's words, as the history view shows them. */
export function gapText(gap: KeptGap) {
  const missed = Math.max(0, gap.untilMs - gap.atMs);
  const seconds = Math.floor(missed / 1000);
  const length = `${Math.floor(seconds / 60)}:${String(seconds % 60).padStart(2, '0')}`;
  return gap.reason
    ? `Not transcribed for ${length}: ${gap.reason} The meeting was resumed.`
    : `Not transcribed for ${length}. The meeting was resumed.`;
}

export interface KeptListing {
  availability: HistoryAvailability;
  meetings: KeptSummary[];
  folders: string[];
  /** Kept meetings that could not be read; not shown, never changed. */
  unreadable: number;
  /** Open commitments across every readable meeting, whatever the search. */
  openCommitments: number;
  /** The words searched for, lowercase, each once. Absent without a search. */
  searchWords?: string[];
  /** Where matching meetings hold those words, for the first 200 of them.
   * Kept in this page's memory only. */
  found?: FoundInMeeting[];
}

export type SearchPlace =
  | 'transcript'
  | 'notes'
  | 'meetingNotes'
  | 'cue'
  | 'title'
  | 'folder'
  | 'speaker';

/** One line that holds searched words, with a short plain-text excerpt. */
export interface SearchHit {
  place: SearchPlace;
  /** 0-based transcript line, cue, or line of the notes. For a speaker name,
   * that speaker's first transcript line, if there is one. */
  line?: number;
  atMs?: number;
  speaker?: string;
  /** A transcript line hidden as a likely echo. */
  echo?: boolean;
  excerpt: string;
  /** How many of the searched words this line holds. */
  words: number;
  /** Other lines in this place that hold every word. */
  more?: number;
}

export interface FoundInMeeting {
  id: string;
  /** The lines are only these lines in this revision of the meeting. */
  revision: number;
  /** Every hit holds every word. Otherwise no single line does. */
  whole: boolean;
  hits: SearchHit[];
}

export interface HistoryStatus {
  deletedContinuation?: boolean;
  availability: HistoryAvailability;
  afterSessionKeep: AfterSessionKeep;
  autoPriorContext: boolean;
  /** Where kept meetings are written, as Rust shows it (`~/…` on macOS
   * and Linux, `%APPDATA%\…` on Windows). Absent from older builds. */
  folder?: string;
  /** The current session's number: Not this one applies to it alone. */
  session: number;
  /** The ended session's kept meeting, once the person kept it or it was
   * auto-saved. */
  kept?: {
    id: string;
    title: string;
    changed: boolean;
    audioSaveError?: string;
  };
  /** The ended session's save failed, and a copy of it waits on disk until
   * the person saves or discards it. */
  copyWaits?: boolean;
  /** The ended session continues a saved meeting that lacks the new part. */
  updatesSaved?: boolean;
  /** An unsaved transcript from a session that did not end normally (a
   * crash, or a quit mid-meeting), found at launch. Counts only. */
  recovery?: {
    startedAtMs: number;
    durationMs: number;
    lines: number;
    offerId: number;
    /** Failed decision being retried for this same unsaved meeting. */
    retryOf?: number;
    continuesKept: boolean;
    uncertainSource?: boolean;
    /** How many more unsaved meetings wait to be offered after this one. */
    waiting?: number;
  };
}

/** What Rust answers for a meeting that is not in the list any more
 * (`Error::Missing`). Every other refusal means it could not be read. */
export const MEETING_NOT_KEPT_MESSAGE = 'That meeting is no longer saved.';

const browserOnly = () =>
  Promise.reject(new Error('Saved meetings are available in the desktop app.'));

export function historyStatus(): Promise<HistoryStatus> {
  if (!desktop)
    return Promise.resolve({
      availability: 'unavailable',
      afterSessionKeep: 'auto',
      autoPriorContext: false,
      session: 0,
    });
  return invoke<HistoryStatus>('meeting_history_status');
}

export function setAfterSessionKeep(mode: AfterSessionKeep) {
  if (!desktop) return browserOnly();
  return invoke<void>('set_after_session_keep', { mode });
}

export function setAutoPriorContext(enabled: boolean) {
  if (!desktop) return browserOnly();
  return invoke<void>('set_auto_prior_context', { enabled });
}

export function keepMeeting(
  title: string,
  includeApplication: boolean,
  newTranscriptSession?: string,
) {
  if (!desktop) return browserOnly();
  return invoke<KeptSummary>('keep_meeting_in_history', {
    title,
    includeApplication,
    ...(newTranscriptSession ? { newTranscriptSession } : {}),
  });
}

/** A part of a kept meeting's local audio recording: where it starts in the
 * meeting and how long each of its tracks is. */
export interface AudioPart {
  part: number;
  offsetMs: number;
  tracks: { track: AudioTrackName; durationMs: number }[];
}
export type AudioTrackName = 'microphone' | 'call';

/** In the order the parts start, which `part` need not follow. */
export function keptMeetingAudioParts(id: string): Promise<AudioPart[]> {
  if (!desktop) return Promise.resolve([]);
  return invoke<AudioPart[]>('kept_meeting_audio_parts', { id });
}

/** Where the parts start that were recorded but do not play: `lost` for good,
 * or `waiting`, safe on disk until a later try moves them into the meeting.
 * Both are empty with recording off. */
export type UnplayedAudio = { lost: number[]; waiting: number[] };

export function keptMeetingMissingAudio(id: string): Promise<UnplayedAudio> {
  if (!desktop) return Promise.resolve({ lost: [], waiting: [] });
  return invoke<UnplayedAudio>('kept_meeting_missing_audio', { id });
}

/** What the saved meeting says about recorded audio that does not play. A
 * resumed meeting names the part: the rest may play, or may never have been
 * recorded. */
export function unplayedAudioTexts(
  { lost, waiting }: UnplayedAudio,
  resumed: boolean,
): string[] {
  const whole = !resumed && lost.length + waiting.length === 1;
  const named = (offsetsMs: number[], one: string, several: string) => {
    if (whole) return `This meeting’s audio ${one}`;
    const starts = new Intl.ListFormat('en').format(offsetsMs.map(clockTime));
    return offsetsMs.length === 1
      ? `The recording that started at ${starts} ${one}`
      : `The recordings that started at ${starts} ${several}`;
  };
  const again =
    'in place yet. TalkQTE will try again when you reopen this meeting.';
  const texts: string[] = [];
  if (lost.length) texts.push(named(lost, 'wasn’t saved.', 'weren’t saved.'));
  if (waiting.length)
    texts.push(named(waiting, `isn’t ${again}`, `aren’t ${again}`));
  return texts;
}

/** One track of one part, as bytes for the player only. */
export function keptMeetingAudio(
  id: string,
  part: number,
  track: AudioTrackName,
): Promise<ArrayBuffer> {
  if (!desktop) return browserOnly();
  return invoke<ArrayBuffer>('kept_meeting_audio', { id, part, track });
}

/** Keep the unsaved transcript found at launch, or discard it. */
export function answerRecovery(
  keep: boolean,
  offerId: number,
  sawSourceWarning?: boolean,
) {
  if (!desktop) return browserOnly();
  return invoke<KeptSummary | null>('answer_recovery', {
    offerId,
    keep,
    ...(sawSourceWarning ? { sawSourceWarning } : {}),
  });
}

export function updateKeptSessionMeeting() {
  if (!desktop) return browserOnly();
  return invoke<KeptSummary>('update_kept_session_meeting');
}

export function keptMeetings(query?: string): Promise<KeptListing> {
  if (!desktop)
    return Promise.resolve({
      availability: 'unavailable',
      meetings: [],
      folders: [],
      unreadable: 0,
      openCommitments: 0,
    });
  return invoke<KeptListing>('kept_meetings', { query: query || null });
}

export function openKeptMeeting(id: string) {
  if (!desktop) return browserOnly();
  return invoke<KeptMeeting>('open_kept_meeting', { id });
}

export function editKeptMeetingNotes(
  id: string,
  revision: number,
  edit: string | null,
) {
  if (!desktop) return browserOnly();
  return invoke<KeptMeeting>('edit_kept_meeting_notes', { id, revision, edit });
}

export function renameKeptMeeting(id: string, title: string) {
  if (!desktop) return browserOnly();
  return invoke<KeptSummary>('rename_kept_meeting', { id, title });
}

/** Removes a saved line's mark, or puts it back. The revision stays. */
export function setKeptLineMark(
  id: string,
  revision: number,
  index: number,
  marked: boolean,
) {
  if (!desktop) return browserOnly();
  return invoke<void>('set_kept_line_mark', { id, revision, index, marked });
}

/** Removes one screen of a saved meeting, or all of them. For good. */
export function removeKeptScreens(
  id: string,
  revision: number,
  screen?: string,
) {
  if (!desktop) return browserOnly();
  return invoke<KeptMeeting>('remove_kept_screens', {
    id,
    revision,
    screen: screen ?? null,
  });
}

/** The picture of one screen of a saved meeting, as a JPEG. */
export function keptScreenPicture(id: string, screen: string) {
  if (!desktop) return browserOnly();
  return invoke<ArrayBuffer>('kept_screen_picture', { id, screen });
}

/** Saves it where the person chooses. False if they chose nothing. */
export function saveKeptScreenPicture(id: string, screen: string) {
  if (!desktop) return browserOnly();
  return invoke<boolean>('save_kept_screen_picture', { id, screen });
}

/** `session` is the snapshot's: another one by now is refused. */
export function sessionScreens(session: string) {
  if (!desktop) return browserOnly();
  return invoke<SessionScreens>('session_screens', { session });
}

/** As `removeKeptScreens`, for the current meeting and what is saved of it.
 * True if that withdrew a question that was out. */
export function removeSessionScreens(session: string, screen?: string) {
  if (!desktop) return browserOnly();
  return invoke<boolean>('remove_session_screens', {
    session,
    screen: screen ?? null,
  });
}

export function renameKeptMeetingSpeaker(
  id: string,
  speakerId: number,
  name: string,
) {
  if (!desktop) return browserOnly();
  return invoke<KeptMeeting>('rename_kept_meeting_speaker', {
    id,
    speakerId,
    name,
  });
}

export function mergeKeptMeetingSpeaker(
  id: string,
  speakerId: number,
  intoSpeakerId: number,
) {
  if (!desktop) return browserOnly();
  return invoke<KeptMeeting>('merge_kept_meeting_speaker', {
    id,
    speakerId,
    intoSpeakerId,
  });
}

export function unmergeKeptMeetingSpeaker(id: string, speakerId: number) {
  if (!desktop) return browserOnly();
  return invoke<KeptMeeting>('unmerge_kept_meeting_speaker', {
    id,
    speakerId,
  });
}

export function createMeetingFolder(name: string) {
  if (!desktop) return browserOnly();
  return invoke<string[]>('create_meeting_folder', { name });
}

export function renameMeetingFolder(oldName: string, newName: string) {
  if (!desktop) return browserOnly();
  return invoke<string[]>('rename_meeting_folder', { oldName, newName });
}

export function deleteMeetingFolder(name: string) {
  if (!desktop) return browserOnly();
  return invoke<string[]>('delete_meeting_folder', { name });
}

export function setKeptMeetingFolder(id: string, folder: string | null) {
  if (!desktop) return browserOnly();
  return invoke<KeptSummary>('set_kept_meeting_folder', { id, folder });
}

export function setKeptMeetingArchived(id: string, archived: boolean) {
  if (!desktop) return browserOnly();
  return invoke<KeptSummary>('set_kept_meeting_archived', { id, archived });
}

/** Why Delete is unavailable during a live session; matches the error Rust
 * returns if a delete is attempted anyway. */
export const DELETE_WHILE_LIVE =
  'Delete meetings when no live session is running.';

export function deleteKeptMeeting(id: string) {
  if (!desktop) return browserOnly();
  return invoke<void>('delete_kept_meeting', { id });
}

export function deleteAllKeptMeetings() {
  if (!desktop) return browserOnly();
  return invoke<number>('delete_all_kept_meetings');
}

export function keptMeetingExportPreview(
  id: string,
  selection?: ExportSelection,
) {
  if (!desktop) return browserOnly();
  return selection
    ? invoke<string>('kept_meeting_export_preview', { id, selection })
    : invoke<string>('kept_meeting_export_preview', { id });
}

export function exportKeptMeeting() {
  if (!desktop) return browserOnly();
  return invoke<boolean>('export_kept_meeting');
}

/** The default title: the meeting's date and time, in the person's locale. */
export function defaultTitle(startedAtMs: number) {
  const when = new Date(startedAtMs);
  return `Meeting, ${when.toLocaleDateString(undefined, {
    day: 'numeric',
    month: 'short',
    year: 'numeric',
  })}, ${when.toLocaleTimeString(undefined, {
    hour: '2-digit',
    minute: '2-digit',
  })}`;
}

export function meetingDate(startedAtMs: number) {
  return (
    new Date(startedAtMs)
      .toLocaleString(undefined, {
        weekday: 'short',
        day: 'numeric',
        month: 'short',
        year: 'numeric',
        hour: '2-digit',
        minute: '2-digit',
      })
      // What follows the last digit, such as "AM", stays on its line.
      .replace(/\s(?=\D*$)/g, '\u00a0')
  );
}

/** The date alone, where the time of day would not help. */
export function meetingDay(startedAtMs: number) {
  return new Date(startedAtMs).toLocaleDateString(undefined, {
    day: 'numeric',
    month: 'short',
    year: 'numeric',
  });
}

export function minutes(durationMs: number) {
  const total = Math.max(0, Math.round(durationMs / 60_000));
  return total < 1 ? 'under a minute' : `${total} min`;
}

export const sourceNames: Record<MeetingSources, string> = {
  microphone: 'Microphone',
  application: 'Application',
  both: 'Microphone and system audio',
};

export function failure(error: unknown, fallback: string) {
  if (error instanceof Error && error.message) return error.message;
  if (typeof error === 'string' && error) return error;
  return fallback;
}

/** Position only this item, retaining all other (including hidden) ordering. */
export function positionKeptMeeting(
  id: string,
  folder: string | null,
  anchorId: string | null,
  placement: 'before' | 'after',
) {
  if (!desktop) return browserOnly();
  return invoke<KeptSummary>('position_kept_meeting', {
    id,
    folder,
    anchorId,
    placement,
  });
}

/** Exact fail-closed message from Rust when a deletion occurred during a
 * series read or pending operation and any source cannot be verified. Never
 * includes meeting titles or excerpts. */
export const SOURCE_UNVERIFIED_AFTER_DELETION_MESSAGE =
  'A source could not be verified after deletion. Open the series again.';

export interface MeetingSeries {
  id: string;
  name: string;
  /** Ordered unique meeting IDs in the person's explicit selection order. */
  meetingIds: string[];
}

export interface MeetingRef {
  id: string;
  revision: number;
}

export interface SeriesListing {
  availability: HistoryAvailability;
  series: MeetingSeries[];
  deletionCounter: number;
}

export type LooseEndSection = 'decisions' | 'openQuestions' | 'actionItems';

export type LooseEndSourceKind = 'note';

export interface LooseEndCitation {
  meetingId: string;
  revision: number;
  sourceKind: LooseEndSourceKind;
  section: LooseEndSection;
  sectionHeading: string;
  /** 1-based line number in the meeting's effective kept notes at `revision`. */
  lineNumber: number;
  /** Exact verbatim line from the effective kept notes. */
  lineText: string;
}

export interface LooseEndItem {
  section: LooseEndSection;
  sectionLabel: string;
  text: string;
  citation: LooseEndCitation;
}

export interface SeriesMeetingEntry {
  meetingId: string;
  title: string;
  revision: number;
  startedAtMs: number;
  archived: boolean;
  hasEffectiveNotes: boolean;
  notesEdited: boolean;
  items: LooseEndItem[];
  openNotesFallback: boolean;
  missingReason?: string;
}

export interface SeriesReadProvenance {
  seriesId: string;
  deletionCounter: number;
  sources: MeetingRef[];
}

export interface SeriesLooseEnds {
  series: MeetingSeries;
  provenance: SeriesReadProvenance;
  meetings: SeriesMeetingEntry[];
  /** Entries the person paired, the newest later meeting first. */
  changes: SeriesChange[];
  /** The open commitments of the linked meetings, newest meeting first. */
  commitments: CommitmentRecord[];
  /** Which of the rows above are chosen for the next call. */
  chosen: SeriesChosen;
}

/** Which rows of one series read are chosen for the next call. Each names a
 * row the same read returned. */
export interface SeriesChosen {
  /** Open questions ticked on this series' page. */
  questions: { meetingId: string; lineNumber: number }[];
  /** Commitments, whichever page they were ticked on. */
  commitments: CommitmentId[];
}

/** What the page sends to tick or untick a row for the next call: IDs and
 * numbers, never the row's words. */
export type NextCallChoice =
  | {
      kind: 'question';
      seriesId: string;
      meetingId: string;
      /** The meeting's revision as the page read it. Not checked to untick. */
      meetingRevision: number;
      /** 1-based line in the meeting's kept notes. */
      lineNumber: number;
    }
  | {
      kind: 'commitment';
      id: CommitmentId;
      /** The series whose page it is ticked on, if any. */
      seriesId?: string;
    };

/** A chosen row as its source reads now. */
export type NextCallRow =
  | {
      kind: 'question';
      seriesId: string;
      seriesName: string;
      meetingTitle: string;
      meetingStartedAtMs: number;
      item: LooseEndItem;
    }
  | {
      kind: 'commitment';
      record: CommitmentRecord;
      seriesId?: string;
      seriesName?: string;
    };

/** How many stored choices lead to no row, by reason. Counts only. */
export interface NextCallGone {
  /** The kept notes behind an open question or a commitment changed. */
  notesChanged: number;
  /** The line a commitment was made from changed, became an echo or went. */
  lineChanged: number;
  closed: number;
  /** The commitment was removed from its meeting. */
  removed: number;
  /** The meeting could not be read. */
  unavailable: number;
}

export interface NextCallListing {
  availability: HistoryAvailability;
  /** In the order they were ticked. */
  rows: NextCallRow[];
  /** Still stored, until `clearNextCall(true)`. */
  gone: NextCallGone;
}

export interface NextCallCleared {
  /** How many stored choices went. */
  removed: number;
  /** Of those, the ones that led to no row, by reason. */
  gone: NextCallGone;
}

/** Rust's refusal when a ticked row is not there as the page read it. */
export const NEXT_CALL_CHANGED_MESSAGE =
  'That changed since this page was read.';

/** Rust's refusal of a choice beyond the 50 the list holds. */
export const NEXT_CALL_FULL_MESSAGE =
  'The list for your next call is full. Untick something first.';

/** Two entries the person paired. TalkQTE never compares them. */
export interface SeriesChange {
  id: string;
  /** The earlier meeting's entry first. */
  sides: [SeriesChangeSide, SeriesChangeSide];
}

export interface SeriesChangeSide {
  meetingId: string;
  section: LooseEndSection;
  /** Absent when the saved notes no longer hold the words that were paired. */
  item?: LooseEndItem;
}

/** Rust's refusal when a cited line no longer holds the same entry. */
export const PAIRED_ENTRY_CHANGED_MESSAGE =
  'That entry changed since this page was read. Choose it again.';

export function listMeetingSeries(): Promise<SeriesListing> {
  if (!desktop)
    return Promise.resolve({
      availability: 'unavailable',
      series: [],
      deletionCounter: 0,
    });
  return invoke<SeriesListing>('list_meeting_series');
}

export function createMeetingSeries(
  name: string,
  members: MeetingRef[],
): Promise<MeetingSeries> {
  if (!desktop) return browserOnly();
  return invoke<MeetingSeries>('create_meeting_series', { name, members });
}

export function addMeetingsToSeries(
  seriesId: string,
  members: MeetingRef[],
): Promise<MeetingSeries> {
  if (!desktop) return browserOnly();
  return invoke<MeetingSeries>('add_meetings_to_series', {
    seriesId,
    members,
  });
}

export function unlinkMeetingFromSeries(
  seriesId: string,
  meetingId: string,
): Promise<MeetingSeries | null> {
  if (!desktop) return browserOnly();
  return invoke<MeetingSeries | null>('unlink_meeting_from_series', {
    seriesId,
    meetingId,
  });
}

export function readMeetingSeriesLooseEnds(
  seriesId: string,
): Promise<SeriesLooseEnds> {
  if (!desktop) return browserOnly();
  return invoke<SeriesLooseEnds>('read_meeting_series_loose_ends', {
    seriesId,
  });
}

/** Keeps two cited entries as a pair and returns its id. */
export function addSeriesChange(
  seriesId: string,
  sides: [LooseEndCitation, LooseEndCitation],
): Promise<string> {
  if (!desktop) return browserOnly();
  return invoke<string>('add_series_change', { seriesId, sides });
}

export function removeSeriesChange(
  seriesId: string,
  changeId: string,
): Promise<void> {
  if (!desktop) return browserOnly();
  return invoke<void>('remove_series_change', { seriesId, changeId });
}

/** Ticks or unticks one row for the next call. Rust checks a tick against
 * what the meeting holds now and stores IDs and numbers only. */
export function setNextCallChoice(
  choice: NextCallChoice,
  on: boolean,
): Promise<void> {
  if (!desktop) return browserOnly();
  return invoke<void>('set_next_call_choice', { choice, on });
}

/** Empties what is chosen for the next call, or with `goneOnly` removes only
 * the choices that lead to no row. */
export function clearNextCall(goneOnly: boolean): Promise<NextCallCleared> {
  if (!desktop) return browserOnly();
  return invoke<NextCallCleared>('clear_next_call', { goneOnly });
}

/** What is chosen for the next call, each row as its source reads now. */
export function listNextCall(): Promise<NextCallListing> {
  if (!desktop)
    return Promise.resolve({
      availability: 'unavailable',
      rows: [],
      gone: {
        notesChanged: 0,
        lineChanged: 0,
        closed: 0,
        removed: 0,
        unavailable: 0,
      },
    });
  return invoke<NextCallListing>('list_next_call');
}

export function verifyMeetingSeriesSources(
  provenance: SeriesReadProvenance,
): Promise<void> {
  if (!desktop) return browserOnly();
  return invoke<void>('verify_meeting_series_sources', { provenance });
}

/** Stable Rust-assigned identity of a confirmed commitment. */
export interface CommitmentId {
  meetingId: string;
  /** 0 for a commitment made from a marked line, which has no notes. */
  notesRevision: number;
  actionId: string;
}

export type CommitmentStatus = 'open' | 'closed';

export type CommitmentSourceRef =
  | {
      kind: 'note';
      lineNumber: number;
      sectionHeading: string;
      lineText: string;
    }
  | {
      kind: 'transcript';
      lineIndex: number;
      atMs: number;
      text: string;
    };

/** Person-entered corrections stored separately from the immutable quote. */
export interface CommitmentCorrection {
  owner?: string;
  due?: string;
  text?: string;
}

/** Persisted confirmed commitment co-located inside a kept meeting's record. */
export interface ConfirmedCommitment {
  actionId: string;
  notesRevision: number;
  sources: CommitmentSourceRef[];
  quotedText: string;
  correction?: CommitmentCorrection;
  status: CommitmentStatus;
  confirmedAtMs: number;
  updatedAtMs: number;
  closedAtMs?: number;
}

/** Cross-meeting projected view of a confirmed commitment with source metadata. */
export interface CommitmentRecord {
  id: CommitmentId;
  meetingTitle: string;
  meetingRevision: number;
  meetingStartedAtMs: number;
  meetingArchived: boolean;
  sources: CommitmentSourceRef[];
  quotedText: string;
  correction: CommitmentCorrection;
  status: CommitmentStatus;
  confirmedAtMs: number;
  updatedAtMs: number;
  closedAtMs?: number;
  /**
   * For a commitment made from a marked line: its line is no longer found, so
   * `sources` is empty and `quotedText` is blank, and it can only be removed.
   */
  needsReconfirmation: boolean;
}

export interface ConfirmCommitmentInput {
  meetingId: string;
  meetingRevision: number;
  notesRevision: number;
  sources: CommitmentSourceRef[];
  quotedText: string;
  correction?: CommitmentCorrection;
}

/**
 * What `keep_line_commitment` takes: a marked line as the saved meeting shows
 * it, and who it is for (`correction.owner`, required).
 */
export interface KeepLineCommitmentInput {
  meetingId: string;
  lineIndex: number;
  atMs: number;
  text: string;
  correction: CommitmentCorrection;
}

export interface UpdateCommitmentInput {
  id: CommitmentId;
  meetingRevision: number;
  correction?: CommitmentCorrection;
  status?: CommitmentStatus;
}

export interface CommitmentFilter {
  owner?: string | null;
  status?: CommitmentStatus | null;
  /** Only this meeting is read, and `owners` then holds its people only. */
  meetingId?: string | null;
  includeStale?: boolean;
}

export interface CommitmentsListing {
  availability: HistoryAvailability;
  commitments: CommitmentRecord[];
  /** Distinct exact owner labels across surviving commitments (never merged). */
  owners: string[];
  deletionCounter: number;
}

export function confirmMeetingCommitment(
  input: ConfirmCommitmentInput,
): Promise<CommitmentRecord> {
  if (!desktop) return browserOnly();
  return invoke<CommitmentRecord>('confirm_meeting_commitment', { input });
}

/** Keeps a marked line of a saved meeting as a commitment. Rust checks that
 * the line is still there as shown, and stores none of its words. */
export function keepLineCommitment(
  input: KeepLineCommitmentInput,
): Promise<CommitmentRecord> {
  if (!desktop) return browserOnly();
  return invoke<CommitmentRecord>('keep_line_commitment', { input });
}

/** Rust's exact words when the line shares its time and words with a line
 * that already has a commitment, found or not. The page adds where that one
 * is. `tests/line-commitments.spec.ts` checks it against the Rust source. */
export const LINE_COMMITMENT_TWIN_MESSAGE =
  'This meeting already has a commitment made from a line with the same time and words. Remove that one to keep this line.';

/** Rust's exact words when the line already has a commitment. They were
 * written for an item confirmed from notes; the page says its own. The same
 * test checks them against the Rust source. */
export const COMMITMENT_EXISTS_MESSAGE =
  'That action item is already confirmed for this revision of the meeting notes.';

/** Whether a commitment was made from a marked line, not from notes. */
export const fromMarkedLine = ({ id }: Pick<CommitmentRecord, 'id'>) =>
  id.notesRevision === 0;

export function updateMeetingCommitment(
  input: UpdateCommitmentInput,
): Promise<CommitmentRecord> {
  if (!desktop) return browserOnly();
  return invoke<CommitmentRecord>('update_meeting_commitment', { input });
}

let lastRemoved: CommitmentId | null = null;
const removalListeners = new Set<() => void>();
/** The commitment this page removed last, the only one Undo can bring back.
 * It is an ID: Rust holds the record. */
export const lastRemovedCommitment = {
  get: () => lastRemoved,
  subscribe: (listener: () => void) => {
    removalListeners.add(listener);
    return () => void removalListeners.delete(listener);
  },
};

export async function removeMeetingCommitment(
  id: CommitmentId,
  meetingRevision: number,
): Promise<void> {
  if (!desktop) return browserOnly();
  await invoke<void>('remove_meeting_commitment', { id, meetingRevision });
  lastRemoved = id;
  removalListeners.forEach((listener) => listener());
}

/** What Undo came to: the same record is back, or nothing changed and trying
 * again cannot help. A failure that can be tried again rejects instead. */
export type CommitmentUndo =
  | { kind: 'restored'; record: CommitmentRecord }
  | { kind: 'ended'; message: string };

/** Puts the last removed commitment back. Only its ID is sent. */
export function undoRemoveMeetingCommitment(
  id: CommitmentId,
): Promise<CommitmentUndo> {
  if (!desktop) return browserOnly();
  return invoke<CommitmentUndo>('undo_remove_meeting_commitment', { id });
}

export function listMeetingCommitments(
  filter?: CommitmentFilter | null,
): Promise<CommitmentsListing> {
  if (!desktop)
    return Promise.resolve({
      availability: 'unavailable',
      commitments: [],
      owners: [],
      deletionCounter: 0,
    });
  return invoke<CommitmentsListing>('list_meeting_commitments', {
    filter: filter ?? null,
  });
}
