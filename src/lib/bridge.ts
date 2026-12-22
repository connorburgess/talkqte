import { invoke, isTauri } from '@tauri-apps/api/core';
import { listen } from '@tauri-apps/api/event';
import type {
  Commands,
  ContextItem,
  CueSnapshot,
  ExportSelection,
  GranolaStatus,
  LiveStatus,
  MergeOutcome,
  PickedNotes,
  SessionMode,
  Snapshot,
  SpeakerNameList,
  UpdateCheckReport,
} from './types';

export const desktop = isTauri();
// The preview adapter is for browser development only. The desktop always uses Rust.
const preview = desktop ? null : import('./preview');
let queue: Promise<unknown> = Promise.resolve();

export async function connect<T extends CueSnapshot>(
  floating: boolean,
  receive: (snapshot: T) => void,
) {
  if (preview)
    return (await preview).connect(
      receive as unknown as (value: Snapshot) => void,
    );
  const unlisten = await listen<T>(
    floating ? 'cue:changed' : 'session:changed',
    ({ payload }) => receive(payload),
  );
  try {
    receive(await invoke<T>('snapshot'));
  } catch (error) {
    unlisten();
    throw error;
  }
  return unlisten;
}

export const TRANSCRIPT_PEEK_MIN_HEIGHT = 232;
export const TRANSCRIPT_PEEK_TALL_HEIGHT = 392;
export const TRANSCRIPT_PEEK_MAX_HEIGHT = 520;

/** `beforeSend` runs when the command leaves the queue; throwing there keeps
 * it from being sent. */
export function command<K extends keyof Commands>(
  name: K,
  args?: Commands[K],
  beforeSend?: () => void,
): Promise<void> {
  const result = queue.then(async () => {
    beforeSend?.();
    return send(name, args);
  });
  queue = result.catch(() => {});
  return result;
}

async function send<K extends keyof Commands>(
  name: K,
  args?: Commands[K],
): Promise<void> {
  if (preview) return (await preview).command(name, args) as unknown as void;
  return invoke<void>(name, args);
}

/** How long the notebook waits for other text before it gives up. */
const SWITCH_LIMIT_MS = 5_000;
const SWITCH_TOO_SLOW = 'TalkQTE did not answer in time. Try again.';

export type Sent = { [K in keyof Commands]: [K, Commands[K]?] }[keyof Commands];

/** Sends a command that replaces the text in Notes and Focus, in order with
 * their saves. Past the limit it fails and the old text stays: not sent if it
 * was still waiting its turn, otherwise undone by `undo` before any later save
 * goes out. Without `undo`, a command already sent is waited for. */
export function replaceText(command: Sent, undo?: Sent): Promise<unknown> {
  let late = false;
  const turn = queue.then(async () => {
    if (late) return;
    if (!undo) limit.lift();
    const reply: unknown = await send(...(command as [keyof Commands]));
    if (late && undo) await send(...(undo as [keyof Commands]));
    return reply;
  });
  queue = turn.catch(() => {});
  const limit = withinLimit(turn, () => (late = true));
  return limit.result;
}

/** Fails if the work is not done within the limit, which `lift` removes. */
export function withinLimit<T>(work: Promise<T>, onLate?: () => void) {
  let timer = 0;
  const lift = () => window.clearTimeout(timer);
  const result = new Promise<T>((resolve, reject) => {
    timer = window.setTimeout(() => {
      onLate?.();
      reject(new Error(SWITCH_TOO_SLOW));
    }, SWITCH_LIMIT_MS);
    void work.then(resolve, reject).finally(lift);
  });
  return { result, lift };
}

/** Returns an ended session to default Notebook Home and returns the active
 * working copy (notes, focus, and session type). */
export async function returnToNotebookHome(): Promise<{
  notes: string;
  focus: string[];
  sessionMode: SessionMode;
} | null> {
  const value = await replaceText(['return_to_notebook_home']);
  const v = value as Partial<{
    notes: unknown;
    focus: unknown;
    sessionMode: unknown;
  }> | null;
  if (
    v &&
    typeof v.notes === 'string' &&
    Array.isArray(v.focus) &&
    v.focus.every((line): line is string => typeof line === 'string')
  ) {
    return {
      notes: v.notes,
      focus: v.focus,
      sessionMode: v.sessionMode === 'interview' ? 'interview' : 'meeting',
    };
  }
  return null;
}

/** Validates and stores the companion transcript peek window height (clamped
 * in Rust to `[232, 520]` and the monitor's work area). */
export async function setCompanionTranscriptHeight(
  height: number,
): Promise<number> {
  const clamped = Math.min(
    TRANSCRIPT_PEEK_MAX_HEIGHT,
    Math.max(TRANSCRIPT_PEEK_MIN_HEIGHT, Math.round(height)),
  );
  if (preview) return clamped;
  return invoke<number>('set_companion_transcript_height', { height: clamped });
}

/** Notifies the companion when Rust applies or clamps transcript peek height. */
export async function watchTranscriptHeight(receive: (height: number) => void) {
  if (preview) return () => {};
  return listen<unknown>('companion:transcript_height', ({ payload }) => {
    if (typeof payload === 'number' && Number.isFinite(payload)) {
      receive(payload);
    }
  });
}

export async function liveStatus() {
  if (preview) return (await preview).liveStatus();
  return invoke<LiveStatus>('live_status');
}

/** The edge of the companion window that stays put when it grows for a
 * cue, as the native side places it: read when the page loads, then sent
 * before each move. Nothing is sent in the browser. */
export async function watchAnchor(receive: (edge: 'top' | 'bottom') => void) {
  if (preview) return () => {};
  const valid = (value: unknown): value is 'top' | 'bottom' =>
    value === 'top' || value === 'bottom';
  // An event is sent just before a move, so it is newer than any answer to
  // the read below that was worked out before it.
  let moved = false;
  const unlisten = await listen<unknown>('companion:anchor', ({ payload }) => {
    if (!valid(payload)) return;
    moved = true;
    receive(payload);
  });
  // Without an answer the page keeps listening and waits for the next move.
  try {
    const edge = await invoke<unknown>('companion_anchor');
    if (!moved && valid(edge)) receive(edge);
  } catch {
    // Nothing to read now; the next move says which edge it is.
  }
  return unlisten;
}

/** Opens a bounded multi-file chooser and lists notes for review; null if canceled. */
export async function pickContextFile() {
  if (preview) return (await preview).pickContextFile();
  return invoke<PickedNotes | null>('pick_context_file');
}

/** Lists an explicitly entered local file; does not import or grant processing. */
export async function readContextFilePath(path: string) {
  if (preview) return (await preview).pickContextFile();
  return invoke<PickedNotes>('read_context_file_path', { path });
}

/** Signs in to Granola in the browser and opens a session; desktop only. */
export async function connectGranola() {
  if (preview) return (await preview).connectGranola();
  return invoke<GranolaStatus>('connect_granola');
}

export async function granolaStatus() {
  if (preview) return (await preview).granolaStatus();
  return invoke<GranolaStatus>('granola_status');
}

/** Lists kept meetings' notes and meeting notes (never transcripts) to choose from. */
export async function listKeptMeetingsForContext() {
  if (preview)
    return {
      fileName: 'kept meetings',
      notes: [],
      skipped: 0,
      asksForDates: false,
    } satisfies PickedNotes;
  return invoke<PickedNotes>('list_kept_meetings_for_context');
}

/** Lists the signed-in person's recent Granola notes to choose from. */
export async function listGranolaNotes() {
  if (preview) return (await preview).listGranolaNotes();
  return invoke<PickedNotes>('list_granola_notes');
}

/** Asks Granola's assistant for candidate focus lines; desktop only. */
export async function suggestGranolaFocus() {
  if (preview) return (await preview).suggestGranolaFocus();
  return invoke<string[]>('suggest_granola_focus');
}

/** Asks Granola once whether the imported notes changed; desktop only. */
export async function checkGranolaUpdates() {
  if (preview) return (await preview).checkGranolaUpdates();
  return invoke<UpdateCheckReport>('check_granola_updates');
}

export async function disconnectGranola() {
  if (preview) return (await preview).disconnectGranola();
  return invoke<GranolaStatus>('disconnect_granola');
}

/** Imports the chosen notes; `dates` fills file notes that have no date. */
export async function importContextNotes(
  ids: string[],
  dates?: Record<string, string>,
) {
  if (preview) return (await preview).importContextNotes(ids, dates);
  return invoke<MergeOutcome>('import_context_notes', { ids, dates });
}

/** Removes every imported note; returns how many were removed. */
export async function removeAllContext() {
  if (preview) return (await preview).removeAllContext();
  return invoke<number>('remove_context_from');
}

/** Reports the imported prior notes and their later changes. */
export async function watchContext(receive: (items: ContextItem[]) => void) {
  if (preview) return (await preview).connectContext(receive);
  let receivedEvent = false;
  const unlisten = await listen<ContextItem[]>(
    'context:changed',
    ({ payload }) => {
      receivedEvent = true;
      receive(payload);
    },
  );
  try {
    const initial = await invoke<ContextItem[]>('context_items');
    // An import/removal event already supplies the complete current list.
    // A delayed startup read must not hide an import or restore a removed copy.
    if (!receivedEvent) receive(initial);
  } catch (error) {
    // Once events have supplied context, an obsolete read failure must not
    // detach the listener and leave later removals invisible.
    if (!receivedEvent) {
      unlisten();
      throw error;
    }
  }
  return unlisten;
}

export async function exportPreview(selection?: ExportSelection) {
  await queue;
  return preview
    ? (await preview).exportPreview()
    : selection
      ? invoke<string>('export_preview', { selection })
      : invoke<string>('export_preview');
}

export async function exportMarkdown() {
  if (preview) return (await preview).exportMarkdown();
  return invoke<boolean>('export_markdown');
}

/** Local, main-only proposals; never invokes a provider or grants processing. */
export async function speakerNameSuggestions(
  session: string,
): Promise<SpeakerNameList> {
  if (preview) return { session, revision: 0, proposals: [] };
  return invoke<SpeakerNameList>('speaker_name_suggestions', { session });
}
