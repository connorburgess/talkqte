// Fictional stand-in for src-tauri/src/prepared_meetings.rs and its
// commands: notes, focus, and session type kept per agenda meeting, in memory
// only. Keys mirror the native ones (occurrence key and start time), and the
// saved meeting must hold the notes before a saved session drops them.
import * as preview from '../../src/lib/preview';
import type { Commands, SessionMode } from '../../src/lib/types';

interface Entry {
  notes: string;
  focus: string[];
  sessionMode?: SessionMode;
  endEpochS: number;
}

const entries = new Map<string, Entry>();
let selected: { key: string; endEpochS: number } | null = null;
let freeCopy: {
  notes: string;
  focus: string[];
  sessionMode: SessionMode;
} | null = null;
let pendingStart: string | null = null;
let started: { session: number; key: string } | null = null;
/** The preparation the session started from, still stored if it is never
 * saved. */
let startedFrom: Entry | null = null;
let current = {
  notes: '',
  focus: [] as string[],
  sessionMode: 'meeting' as SessionMode,
};
const drops: { session: number; savedNotes: string; hadNotes: string }[] = [];

declare global {
  interface Window {
    preparedTest: {
      /** The next command that replaces the text does so, but its answer
       * waits for `answer`. */
      holdAnswer: () => void;
      answer: () => void;
      /** The next such command is refused and changes nothing. */
      refuse: (message: string) => void;
      entries: () => Record<string, Entry>;
      drops: () => typeof drops;
      put: (
        occurrenceKey: string,
        startEpochS: number,
        entry: Partial<Entry>,
      ) => void;
    };
  }
}

const key = (occurrenceKey: string, startEpochS: number) =>
  `${occurrenceKey}|${startEpochS}`;

function setEngine(notes: string, focus: string[], sessionMode: SessionMode) {
  current = { notes, focus: [...focus], sessionMode };
  preview.command('update_notes', { notes, text: 0 });
  try {
    preview.command('set_focus', { lines: focus, text: 0 });
  } catch {
    preview.command('set_focus', { lines: [], text: 0 });
  }
  preview.command('set_session_mode', { mode: sessionMode, text: 0 });
}

function save() {
  if (!selected) return;
  if (
    !current.notes.trim() &&
    current.focus.length === 0 &&
    current.sessionMode === 'meeting'
  )
    entries.delete(selected.key);
  else
    entries.set(selected.key, {
      notes: current.notes,
      focus: [...current.focus],
      ...(current.sessionMode === 'interview'
        ? { sessionMode: 'interview' as const }
        : {}),
      endEpochS: selected.endEpochS,
    });
}

/** The notebook's edits, as the native update_notes, set_focus, and
 * set_session_mode see them. */
export function noteChanged(notes: string, live: boolean) {
  current.notes = notes;
  if (!live) save();
}
export function focusChanged(lines: string[], live: boolean) {
  current.focus = lines.map((line) => line.trim()).filter(Boolean);
  if (!live) save();
}
export function sessionModeChanged(mode: SessionMode, live: boolean) {
  current.sessionMode = mode;
  if (!live) save();
}

let refusal = '';
let held: Promise<void> | null = null;
let answer = () => {};
export function refuseIfAsked() {
  const message = refusal;
  refusal = '';
  if (message) throw message;
}
export async function answered() {
  const waiting = held;
  held = null;
  await waiting;
}

export function handle(command: string, args: unknown): unknown {
  switch (command) {
    case 'select_prepared_meeting': {
      const a = args as Commands['select_prepared_meeting'];
      if (!selected) freeCopy = { ...current, focus: [...current.focus] };
      const k = key(a.occurrenceKey, a.startEpochS);
      const saved = entries.get(k);
      selected = { key: k, endEpochS: a.endEpochS };
      setEngine(
        saved?.notes ?? '',
        saved?.focus ?? [],
        saved?.sessionMode ?? 'meeting',
      );
      return {
        notes: current.notes,
        focus: [...current.focus],
        sessionMode: current.sessionMode,
      };
    }
    case 'unselect_prepared_meeting': {
      if (selected) {
        selected = null;
        if (freeCopy) {
          setEngine(freeCopy.notes, freeCopy.focus, freeCopy.sessionMode);
        }
        freeCopy = null;
      }
      return {
        notes: current.notes,
        focus: [...current.focus],
        sessionMode: current.sessionMode,
      };
    }
    case 'prepared_meeting_markers': {
      const { meetings } = args as Commands['prepared_meeting_markers'];
      return meetings.map((m) => {
        const entry = entries.get(key(m.occurrenceKey, m.startEpochS));
        return {
          notes: !!entry?.notes.trim(),
          focus: !!entry?.focus.length,
          sessionMode: entry?.sessionMode === 'interview',
        };
      });
    }
  }
  return undefined;
}

/** Start: a prepared meeting's session is tied to it once it runs. */
export function beginStart() {
  pendingStart = selected?.key ?? null;
  startedFrom = null;
  if (pendingStart)
    startedFrom = structuredClone(entries.get(pendingStart) ?? null);
  selected = null;
}
export const preparationStarted = () => startedFrom;
/** A free draft set aside earlier, which a session without a prepared meeting
 * begins with instead of the text on screen. */
export function takeFreeCopyForStart() {
  const draft = pendingStart ? null : freeCopy;
  if (!draft) return null;
  freeCopy = null;
  setEngine(draft.notes, draft.focus, draft.sessionMode);
  return draft;
}
/** The same draft once the notebook is ready again: not while a meeting is
 * still selected. */
export const takeFreeCopyForReady = () =>
  selected ? null : takeFreeCopyForStart();
export function sessionRunning(session: number) {
  if (pendingStart) started = { session, key: pendingStart };
  pendingStart = null;
}

/** After the saved meeting is recorded, with the notes it holds. */
export function sessionKept(
  session: number,
  savedNotes: string,
  savedFocus: string[],
) {
  if (!started || started.session !== session) return;
  const k = started.key;
  started = null;
  const entry = entries.get(k);
  if (!entry) return;
  const prepared = entry.notes.trim();
  drops.push({ session, savedNotes, hadNotes: entry.notes });
  if (prepared && savedNotes.includes(prepared)) entry.notes = '';
  if (
    entry.focus.length > 0 &&
    entry.focus.every((line) => savedFocus.includes(line))
  )
    entry.focus = [];
  if (entry.sessionMode) delete entry.sessionMode;
  if (!entry.notes.trim() && entry.focus.length === 0 && !entry.sessionMode)
    entries.delete(k);
}

export function clear() {
  entries.clear();
  started = null;
}

/** Resets prepared selection when returning from an ended session to Notebook
 * Home, restoring any free working copy set aside before the meeting. */
export function resetToHome(): {
  notes: string;
  focus: string[];
  sessionMode: SessionMode;
} {
  selected = null;
  started = null;
  pendingStart = null;
  const restored = freeCopy
    ? {
        notes: freeCopy.notes,
        focus: [...freeCopy.focus],
        sessionMode: freeCopy.sessionMode,
      }
    : { notes: '', focus: [], sessionMode: 'meeting' as SessionMode };
  freeCopy = null;
  setEngine(restored.notes, restored.focus, restored.sessionMode);
  return restored;
}

window.preparedTest = {
  holdAnswer: () => {
    held = new Promise((resolve) => (answer = resolve));
  },
  answer: () => answer(),
  refuse: (message) => {
    refusal = message;
  },
  entries: () => structuredClone(Object.fromEntries(entries)),
  drops: () => structuredClone(drops),
  put: (occurrenceKey, startEpochS, entry) =>
    entries.set(key(occurrenceKey, startEpochS), {
      notes: entry.notes ?? '',
      focus: entry.focus ?? [],
      ...(entry.sessionMode === 'interview'
        ? { sessionMode: 'interview' as const }
        : {}),
      endEpochS: entry.endEpochS ?? startEpochS + 3_600,
    }),
};
