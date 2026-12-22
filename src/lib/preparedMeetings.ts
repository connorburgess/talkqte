// Notes, focus, and session type kept for one calendar meeting before it starts
// (src-tauri/src/prepared_meetings.rs). Calls go through the bridge's queue,
// so they stay in order with note, focus, and session-type edits.
import { command, replaceText, type Sent } from './bridge';
import type { SessionMode } from './types';

/** The notebook's notes, focus, and session type after selecting or unselecting. */
export interface WorkingCopy {
  notes: string;
  focus: string[];
  sessionMode: SessionMode;
}

export interface PreparedMarker {
  notes: boolean;
  focus: boolean;
  sessionMode: boolean;
}

function workingCopy(value: unknown): WorkingCopy | null {
  const v = value as Partial<WorkingCopy> | null | undefined;
  return v &&
    typeof v.notes === 'string' &&
    Array.isArray(v.focus) &&
    v.focus.every((line) => typeof line === 'string')
    ? {
        notes: v.notes,
        focus: v.focus,
        sessionMode: v.sessionMode === 'interview' ? 'interview' : 'meeting',
      }
    : null;
}

export interface PreparedMeeting {
  occurrenceKey: string;
  startEpochS: number;
  endEpochS: number;
  title: string;
}

/** Opens a meeting's notes, focus, and session type, or the free working copy
 * for null. If that takes too long, `shown` is what stays open. */
export async function openPreparedMeeting(
  next: PreparedMeeting | null,
  shown: PreparedMeeting | null,
): Promise<WorkingCopy | null> {
  return workingCopy(await replaceText(opening(next), opening(shown)));
}

function opening(meeting: PreparedMeeting | null): Sent {
  if (!meeting) return ['unselect_prepared_meeting'];
  const { occurrenceKey, startEpochS, endEpochS, title } = meeting;
  return [
    'select_prepared_meeting',
    { occurrenceKey, startEpochS, endEpochS, title },
  ];
}

export async function preparedMeetingMarkers(
  meetings: { occurrenceKey: string; startEpochS: number }[],
): Promise<PreparedMarker[]> {
  if (meetings.length === 0) return [];
  const value: unknown = await command('prepared_meeting_markers', {
    meetings,
  });
  return Array.isArray(value) && value.length === meetings.length
    ? value.map((m: Partial<PreparedMarker> | null) => ({
        notes: !!m?.notes,
        focus: !!m?.focus,
        sessionMode: !!m?.sessionMode,
      }))
    : meetings.map(() => ({ notes: false, focus: false, sessionMode: false }));
}
