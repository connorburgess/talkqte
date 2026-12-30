export type Status = 'ready' | 'running' | 'paused' | 'ended';
export interface Segment {
  id: string;
  atMs: number;
  speaker: string;
  speakerId?: number;
  text: string;
  /** Optional live interim/partial state; finalized segments omit or set false. */
  partial?: boolean;
}
/** Only the cited sources, not the evaluator's entire selected context. */
export interface CueSource {
  id: string;
  revision: number;
  text: string;
  provenance:
    | { kind: 'transcript'; atMs: number; speaker: string }
    | {
        kind: 'priorNote';
        provider: 'file' | 'granola' | 'history';
        date: string;
        title: string;
      };
}
export interface Cue {
  id: string;
  kind: string;
  question: string;
  evidence: string;
  /** Evaluated cues disclose every cited source separately. */
  sources?: CueSource[];
  sourceId: string;
  remainingMs: number;
  totalMs: number;
  held: boolean;
  resolvedBy: {
    sourceId: string;
    evidence: string;
    sources?: CueSource[];
  } | null;
  /** Set for a context reminder: the imported note it quotes. */
  note: {
    title: string;
    sourceDate: string;
    provider: string;
    /** Set when the last update check could not confirm the quoted copy. */
    unconfirmed?: { lastConfirmedMs: number | null };
  } | null;
  /** The line uses words from a focus line: shown sooner, kept longer. */
  aboutFocus: boolean;
}
/** One eligible locally selected prior note projected into an explicitly opened
 * dock peek. Preserves source identity, date, revision, and unconfirmed status;
 * withheld or removed notes are never included. */
export interface DockPriorNote {
  provider: ContextItem['provider'];
  sourceId: string;
  title: string;
  sourceDate: string;
  excerpt: string;
  revision: number;
  unconfirmed?: boolean;
}
/** Narrow read-only prepared-notes projection for explicit dock peek.
 * Local notebook content only: viewing in the dock never sends notes to any
 * provider and never grants or widens cue processing. */
export interface DockPreparedNotes {
  notes: string;
  focus?: string[];
  priorNotes?: DockPriorNote[];
  sessionMode?: SessionMode;
}
/** The quiet live list kept beside the cues: topics in this build;
 * decisions, actions and open questions when switched on in Rust. Rust owns it; the notebook and dock only render it. */
export type ListSection = 'decision' | 'action' | 'question' | 'topic';
export type ListItemState =
  'open' | 'done' | 'cancelled' | 'reversed' | 'parked' | 'answered';
export type ListPhase =
  'waiting' | 'updated' | 'skipped' | 'paused' | 'off' | 'stopped' | 'ended';
export interface ListCitation {
  /** The transcript line's id, to focus it in the notebook. */
  id: string;
  atMs: number;
  text: string;
}
export interface ListItem {
  id: string;
  section: ListSection;
  text: string;
  /** Resolved on this device: the session name, a speaker's custom name,
   * "You" or "Them". Absent when nobody was named. */
  owner?: string;
  you?: boolean;
  due?: string;
  state: ListItemState;
  addedAtMs: number;
  changedAtMs: number;
  /** The topic being talked about now. */
  current?: boolean;
  /** The decision this one reversed. */
  replaces?: string;
  citations: ListCitation[];
  /** A line it cites was removed from the transcript. */
  sourceRemoved?: boolean;
}
export interface LiveList {
  phase: ListPhase;
  updatedAtMs?: number;
  /** Why the list stopped, as the end of a sentence. */
  stopReason?: string;
  /** The sections this build keeps, in order. */
  sections: ListSection[];
  items: ListItem[];
}
export interface ListPeekItem {
  id: string;
  section: ListSection;
  text: string;
  owner?: string;
  you?: boolean;
  due?: string;
  changedAtMs: number;
  /** The topic talked about now. */
  current?: boolean;
  /** The newest cited line, to open the notebook at. */
  line?: string;
}
export interface ListPeek {
  phase: ListPhase;
  updatedAtMs?: number;
  /** Why the list stopped, as the notebook's status line says it. */
  stopReason?: string;
  elapsedMs: number;
  items: ListPeekItem[];
  sections: ListSection[];
}
export interface CueSnapshot {
  revision: number;
  status: Status;
  /** A live session fed by transcription. */
  live: boolean;
  /** True when the session started automatically when a call began. */
  autoStarted?: boolean;
  /** Browser preview and test stand-in only: a replay of a fictional
   * conversation that captures nothing. The desktop app never sends it. */
  simulated?: boolean;
  /** Suppresses cues while the live microphone and transcript continue. */
  /** A call seems to be starting: the offer, when the person turned the
   * prompt on. */
  callPrompt?: import('../components/CallPrompt').CallPromptOffer;
  /** An upcoming calendar meeting pre-call prompt, when opt-in Calendar
   * prompts are enabled. Narrow metadata only. */
  calendarPrompt?: import('../components/CalendarPrompt').CalendarPromptOffer;
  /** A previously active call went inactive while a live session is running. */
  callEndPrompt?: import('../components/CallEndPrompt').CallEndPromptOffer;
  /** An ended non-empty live session prompt: counts and keep status only. */
  endPrompt?: EndPrompt;
  /** True while a live running session (not stopping) has locally prepared
   * content eligible for explicit dock peek. Carries no note content itself. */
  hasPreparedNotes?: boolean;
  /** Native-owned validated dock peek state; cleared on close, new cue,
   * hide, Stop, session replacement, or clearing all prepared content. */
  notesPeekOpen?: boolean;
  /** Narrow read-only prepared-notes projection, emitted only while
   * `notesPeekOpen` is true during an active live session. */
  preparedNotes?: DockPreparedNotes | null;
  /** How many transcript lines the running live session has, so the
   * companion can show that transcription is working. A count only. */
  transcriptCount?: number;
  /** Native-owned companion transcript peek state; cleared on close, new
   * cue, hide, Stop, session replacement, or opening the notes peek. */
  transcriptPeekOpen?: boolean;
  /** The last few transcript lines, as the notebook shows them, emitted only
   * while `transcriptPeekOpen` is true during a running live session. */
  transcriptPeek?: Segment[];
  /** The running session keeps a live list: the bar offers its control. */
  listOn?: boolean;
  /** Live list items added or changed since its peek was last open. */
  listCount?: number;
  /** How the list stands while `listOn`; a state only, never content. */
  listState?: 'on' | 'off' | 'paused' | 'stopped';
  /** Why the list stopped, when `listState` is `stopped`. */
  listStopReason?: string;
  listPeekOpen?: boolean;
  listPeekTall?: boolean;
  /** The read-only list peek, only while it is open. */
  listPeek?: ListPeek;
  cuesPaused: boolean;
  cue: Cue | null;
  overlayEnabled: boolean;
  companionPosition: 'bottomRight' | 'topCenter' | 'topLeft' | 'topRight';
  questionSize: 'standard' | 'large';
  sensitivity: 'balanced' | 'quiet' | 'focused';
  /** Whether "Mentioned you" cues show (Settings; experimental, off unless turned on). */
  mentionCues?: boolean;
  /** The session's audio is being recorded on this Mac (the dock says so). */
  recordingAudio?: boolean;
  /** Reading the text in the meeting window: a state only, never content.
   * Absent unless it was on when the session started. */
  screenReading?: import('./screenReading').ScreenReadingState;
  /** Present while a model connection may send conversation lines off the
   * device: `sending` while a request is on its way. */
  model?: 'on' | 'sending' | 'stopped';
  /** Why sending stopped, when `model` is `stopped`. */
  modelIssue?: import('./processing').ProcessingIssue;
  modelProvider?: string;
  modelLab?: boolean;
  /** macOS builds: the running session is fed by a selected
   * application alone, with no microphone. */
  sourceSession?: boolean;
  /** Where a live session's audio is transcribed: present for every live
   * session, which only a development build with cloud transcription can
   * start. */
  transcription?: import('./transcription').CloudTranscription;
  /** The capture sources this live session was started with. */
  sources?: import('./transcription').SessionSources;
}
export type SessionMode = 'meeting' | 'interview';
export interface SpeakerNameProposal {
  id: string;
  speakerId: number;
  name: string;
  conflicted: boolean;
  sources: { id: string; atMs: number; text: string }[];
  /** Why the name is offered: an introduction, or the participant Google
   * Meet showed speaking during the cited lines. Absent means introduction. */
  evidence?: 'introduction' | 'callApp';
  /** Other speakers Meet showed under the same participant (a room device,
   * or one voice split in two): no name can be used from this offer. */
  sharedWith?: number[];
  /** Calendar attendee evidence: the side of the one attendee of the
   * prepared meeting the name matches. `ours` shares the account's email
   * domain (offered as Teammate), `theirs` does not (External). Attendee
   * names are never sent to the notebook. */
  side?: 'ours' | 'theirs';
}
export interface SpeakerNameList {
  session: string;
  revision: number;
  proposals: SpeakerNameProposal[];
}
export interface ShownCue {
  atMs: number;
  kind: string;
  question: string;
  evidence: string;
}
export interface ExportSelection {
  includeCues?: boolean;
  cueIndices?: number[];
  includeTranscript?: boolean;
  transcriptIndices?: number[];
}
export interface Snapshot extends CueSnapshot {
  clearedWorkingCopy?: number;
  /** Goes up each time a start, a deletion or the end of a session that heard
   * nothing opens other notes and focus than those the notebook showed. */
  text?: number;
  /** The text before each of those, by the `text` that replaced it, until its
   * meeting is deleted: what is stored nowhere else, the notebook goes on
   * showing. */
  replaced?: {
    title?: string;
    text: number;
    /** What is stored of it. Only the latest has these. */
    notes?: string;
    focus?: string[];
  }[];
  /** Settings: the agenda time check near the end of a calendar meeting
   * (on unless turned off). */
  timeCheck?: boolean;
  /** Whether this build can show the time check at all; while it cannot,
   * Settings hides its switch and `timeCheck` keeps the stored choice. */
  timeCheckAvailable?: boolean;
  /** Settings: keep a local audio recording of each session (off unless
   * turned on; macOS only). */
  recordAudio?: boolean;
  /** This session's local audio recording, while it records or after it
   * stopped. */
  recording?: { on: boolean; captured?: boolean; stopped?: string };
  /** Present while the disk keeps refusing this session's recovery copy;
   * `lastAtMs` is the session clock at the last good one, if any. */
  recoveryCopy?: { lastAtMs?: number };
  /** Main-only invalidation; proposal bodies are queried separately. */
  speakerNameRevision?: number;
  session: string;
  title: string;
  description: string;
  elapsedMs: number;
  durationMs: number;
  transcript: Segment[];
  notes: string;
  /** Session-only; used to notice questions asked of the user by name. */
  userName: string | null;
  /** Session-only: what matters in this meeting, one short line each. */
  focus: string[];
  /** Explicit intent, kept for this app launch; never inferred from speech. */
  sessionMode?: SessionMode;
  /** Session-only: include the transcript and cues shown in the export. */
  keepMeeting?: boolean;
  /** Session-only: where this session's model-written notes stand. */
  meetingNotes?: import('./meetingNotes').MeetingNotesPhase;
  /** Optional default meeting title from an opt-in calendar match. */
  meetingTitle?: string;
  /** Session-only: custom names for diarized remote speakers (0-based ID -> name). */
  speakerNames?: Record<number, string>;
  /** Session-only: speakers marked as the same person as another
   * (0-based ID -> the ID it joins). Labels only: lines keep their own ID. */
  speakerMerges?: Record<number, number>;
  /** IDs of the lines marked in the running session, held by Rust. */
  markedLines?: string[];
  /** How much text from a shared screen this meeting has, and a number that
   * changes whenever that does. Absent without any. */
  screens?: { kept: number; dropped: number; changes: number };
  /** The session's live list, when the session keeps one. */
  liveList?: LiveList;
  /** Conversation cues shown during this session, for choosing individual cues
   * in the export preview. */
  shownCues?: ShownCue[];
}
export type EndPromptState = 'ask' | 'saved' | 'kept';
export type EndPromptAction =
  'keep' | 'writeNotes' | 'open' | 'delete' | 'dismiss';
export interface EndPrompt {
  session: number;
  state: EndPromptState;
  transcriptLines: number;
  hasNotes: boolean;
  error?: string;
}
export type Commands = {
  set_live_cues_paused: { paused: boolean };
  /** Turn the live list off or on for this session; cues carry on. */
  set_live_list_off: { off: boolean };
  respond_to_cue: { id: string; response: 'dismiss' };
  /** Holds the cue until it is dismissed. */
  inspect_cue: { id: string };
  set_companion_position: { value: CueSnapshot['companionPosition'] };
  set_question_size: { value: CueSnapshot['questionSize'] };
  /** This and the two below name the text they are for (`Snapshot.text`). */
  update_notes: { notes: string; text: number };
  set_sensitivity: { value: Snapshot['sensitivity'] };
  set_mention_cues: { enabled: boolean };
  set_time_check: { enabled: boolean };
  set_record_audio: { enabled: boolean };
  set_user_name: { name: string | null };
  set_focus: { lines: string[]; text: number };
  /** Makes a Home agenda meeting's saved notes, focus, and session type the
   * notebook's; returns them. */
  select_prepared_meeting: {
    occurrenceKey: string;
    startEpochS: number;
    endEpochS: number;
    title: string;
  };
  /** Brings back the free working copy; returns it. */
  unselect_prepared_meeting: undefined;
  /** Which agenda meetings have notes, focus, or session type saved for them. */
  prepared_meeting_markers: {
    meetings: { occurrenceKey: string; startEpochS: number }[];
  };
  set_session_mode: { mode: SessionMode; text: number };
  set_overlay: { enabled: boolean };
  set_companion_notes_peek: { open: boolean };
  set_companion_transcript_peek: { open: boolean };
  /** Open or close the dock's live list peek; `tall` shows more items. */
  set_companion_list_peek: { open: boolean; tall?: boolean };
  /** Include this session's transcript and cues shown in the export. */
  set_keep_meeting: { keep: boolean };
  /** Keep a line marked as a likely echo as the person's own, or remove it. */
  resolve_echo_line: { id: string; keep: boolean };
  /** Mark or unmark a line for this session's Marks list. */
  mark_transcript_line: { session: string; id: string; marked: boolean };
  /** Rename a diarized remote speaker across this session's transcript. */
  rename_speaker: { session: string; speakerId: number; name: string };
  /** Mark a diarized speaker as the same person as another (labels only). */
  merge_speaker: { session: string; speakerId: number; intoSpeakerId: number };
  /** Undo `merge_speaker`: the speaker's lines show their own label again. */
  unmerge_speaker: { session: string; speakerId: number };
  respond_speaker_name: {
    session: string;
    candidateId: string;
    accept: boolean;
    /** Apply the matched attendee's side (Teammate or External) instead of
     * the name. */
    side?: boolean;
  };
  /** `application`: the review of an application to hear beside the
   * microphone; the session declares it, and its review names both. */
  /** `checkOnly` rejects if the start would be refused, and starts nothing. */
  start_live_session:
    { application?: string; title?: string; checkOnly?: boolean } | undefined;
  stop_live_session: undefined;
  /** Continue the meeting that just ended, into the same saved meeting. */
  resume_live_session: { checkOnly?: boolean } | undefined;
  /** Dismiss the ended session and return to default Notebook Home (Ready). */
  return_to_notebook_home: { discard: boolean };
  turn_off_processing: undefined;
  respond_to_call_prompt: {
    id: number;
    answer: import('../components/CallPrompt').CallPromptAnswer;
  };
  respond_to_calendar_prompt: {
    id: number;
    answer: import('../components/CalendarPrompt').CalendarPromptAnswer;
  };
  respond_to_call_end_prompt: {
    id: number;
    answer: import('../components/CallEndPrompt').CallEndPromptAnswer;
  };
  respond_to_end_prompt: {
    session: number;
    action: EndPromptAction;
  };
  cancel_context_import: undefined;
  remove_context_item: { provider: ContextItem['provider']; sourceId: string };
  cancel_granola_sign_in: undefined;
  stop_granola_update_check: undefined;
};
/** What the notebook may know about the Granola connection; never identity. */
export interface GranolaStatus {
  connected: boolean;
  tools: string[];
  /** Whether this connection can verify its workspace for an update check. */
  updateCheck?: boolean;
  freshness?: NoteFreshness[];
}
/** What the last explicit update check found for one imported Granola note. */
export interface NoteFreshness {
  sourceId: string;
  /** The revision of the kept copy this finding is about. */
  revision: number;
  state: 'current' | 'updated' | 'notVerified';
  reason:
    | 'missing'
    | 'withdrawn'
    | 'unversioned'
    | 'older'
    | 'unreadable'
    | 'unavailable'
    | 'expired'
    | 'revoked'
    | 'rateLimited'
    | 'unsupportedFormat'
    | 'workspace'
    | 'timedOut'
    | null;
  /** When a check last confirmed or updated the copy, by this device's clock. */
  verifiedAtMs: number | null;
  /** Granola's own update time for the kept copy, if it gave one. */
  providerUpdatedAtMs: number | null;
}
export interface UpdateCheckReport {
  status:
    | 'checked'
    | 'cancelled'
    | 'reimported'
    | 'removed'
    | 'removedOrReimported'
    | 'timedOut'
    | 'workspaceUnverified'
    | 'workspaceChanged'
    | 'unavailable'
    | 'expired'
    | 'revoked'
    | 'rateLimited'
    | 'unsupportedFormat';
  retryAfterS: number | null;
  notes: NoteFreshness[];
}
/** One prior note the user imported; never mistaken for the conversation. */
export interface ContextItem {
  provider: 'granola' | 'file' | 'history';
  sourceId: string;
  title: string;
  sourceDate: string;
  excerpt: string;
  /** Original trimmed character count when shortened to 2,000 characters. */
  originalChars?: number;
  revision: number;
  /** True when TalkQTE pre-selected this kept meeting for the session. */
  autoSelected?: boolean;
}
export interface NoteSummary {
  fileName?: string;
  sourceId: string;
  title: string;
  /** Empty when a Markdown or plain-text file gives no date. */
  sourceDate: string;
  preview: string;
  /** Original trimmed character count when the note exceeds 2,000 characters. */
  originalChars?: number;
}
export interface PickedNotes {
  files?: { fileName: string; noteCount: number; error: string | null }[];
  fileName: string;
  notes: NoteSummary[];
  /** Notes in the file not listed: beyond the limit of 200, or repeated. */
  skipped: number;
  /** A file source: undated notes offer an optional source date. */
  asksForDates?: boolean;
}
export interface MergeOutcome {
  added: number;
  updated: number;
  unchanged: number;
  overLimit: number;
  rejected: number;
  /** Added or updated notes shortened to the 2,000-character excerpt limit. */
  shortened?: number;
}
export interface LiveStatus {
  available: boolean;
  reason: string | null;
  /** The cloud service this launch transcribes with, when one is selected. */
  transcription?: string;
  /** What Start hears and sends to `transcription`, in the processing
   * review's words. */
  audioSources?: string;
  /** The cue provider configured for live sessions, when available. */
  cueProvider?: string | null;
  /** The next session keeps the quiet live list (own key, setting on). */
  liveList?: boolean;
}
export function clockTime(ms: number) {
  const seconds = Math.floor(ms / 1000);
  return `${Math.floor(seconds / 60)}:${String(seconds % 60).padStart(2, '0')}`;
}
