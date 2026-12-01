// Fictional stand-in for src-tauri/src/prepared_meetings.rs and its
// commands: notes and focus kept per agenda meeting, in memory only. Keys
// mirror the native ones (occurrence key and start time), and the saved
// meeting must hold the notes before a saved session drops them.
import * as preview from '../../src/lib/preview';
import type { Commands } from '../../src/lib/types';

interface Entry {
  notes: string;
  focus: string[];
  endEpochS: number;
}

const entries = new Map<string, Entry>();
let selected: { key: string; endEpochS: number } | null = null;
let freeCopy: { notes: string; focus: string[] } | null = null;
let pendingStart: string | null = null;
let started: { session: number; key: string } | null = null;
let current = { notes: '', focus: [] as string[] };
const drops: { session: number; savedNotes: string; hadNotes: string }[] = [];

declare global {
  interface Window {
    preparedTest: {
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

function setEngine(notes: string, focus: string[]) {
  current = { notes, focus: [...focus] };
  preview.command('update_notes', { notes });
  try {
    preview.command('set_focus', { lines: focus });
  } catch {
    preview.command('set_focus', { lines: [] });
  }
}

function save() {
  if (!selected) return;
  if (!current.notes.trim() && current.focus.length === 0)
    entries.delete(selected.key);
  else
    entries.set(selected.key, {
      notes: current.notes,
      focus: [...current.focus],
      endEpochS: selected.endEpochS,
    });
}

/** The notebook's edits, as the native update_notes and set_focus see them. */
export function noteChanged(notes: string, live: boolean) {
  current.notes = notes;
  if (!live) save();
}
export function focusChanged(lines: string[], live: boolean) {
  current.focus = lines.map((line) => line.trim()).filter(Boolean);
  if (!live) save();
}

export function handle(command: string, args: unknown): unknown {
  switch (command) {
    case 'select_prepared_meeting': {
      const a = args as Commands['select_prepared_meeting'];
      if (!selected) freeCopy = { ...current, focus: [...current.focus] };
      const k = key(a.occurrenceKey, a.startEpochS);
      const saved = entries.get(k);
      selected = { key: k, endEpochS: a.endEpochS };
      setEngine(saved?.notes ?? '', saved?.focus ?? []);
      return { notes: current.notes, focus: [...current.focus] };
    }
    case 'unselect_prepared_meeting': {
      if (selected) {
        selected = null;
        if (freeCopy) setEngine(freeCopy.notes, freeCopy.focus);
        freeCopy = null;
      }
      return { notes: current.notes, focus: [...current.focus] };
    }
    case 'prepared_meeting_markers': {
      const { meetings } = args as Commands['prepared_meeting_markers'];
      return meetings.map((m) => {
        const entry = entries.get(key(m.occurrenceKey, m.startEpochS));
        return {
          notes: !!entry?.notes.trim(),
          focus: !!entry?.focus.length,
        };
      });
    }
  }
  return undefined;
}

/** Start: a prepared meeting's session is tied to it once it runs. */
export function beginStart() {
  pendingStart = selected?.key ?? null;
  selected = null;
}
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
  if (!entry.notes.trim() && entry.focus.length === 0) entries.delete(k);
}

export function clear() {
  entries.clear();
  started = null;
}

window.preparedTest = {
  entries: () => structuredClone(Object.fromEntries(entries)),
  drops: () => structuredClone(drops),
  put: (occurrenceKey, startEpochS, entry) =>
    entries.set(key(occurrenceKey, startEpochS), {
      notes: entry.notes ?? '',
      focus: entry.focus ?? [],
      endEpochS: entry.endEpochS ?? startEpochS + 3_600,
    }),
};
