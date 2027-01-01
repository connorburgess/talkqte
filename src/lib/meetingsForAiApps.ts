import { invoke } from '@tauri-apps/api/core';
import { useEffect, useSyncExternalStore } from 'react';
import { desktop } from './bridge';
import type { KeptSummary } from './meetingHistory';

/** Why the switch cannot be changed in this launch. `unread` is this page's
 * own reason: Rust gave no answer, so what the settings file says is not
 * known here. */
export type AiAppsFixed = 'labRun' | 'newerSettings' | 'noFolder' | 'unread';

/** Whether AI apps on this computer may read the kept meetings a person
 * shares, as the settings file says. Rust answers from the file, because
 * the program an AI app starts reads the file and not this app's memory. */
export interface MeetingsForAiApps {
  on: boolean;
  canChange: boolean;
  fixed?: AiAppsFixed;
  /** The path of the running TalkQTE executable, shown for the person to
   * copy. It is never logged or sent. */
  executable?: string;
}

export const AI_APPS_FIXED_REASON: Record<AiAppsFixed, string> = {
  labRun:
    'This can’t be changed in a lab run: lab runs don’t share meetings with AI apps.',
  newerSettings:
    'This can’t be changed here: your settings were saved by a newer version of TalkQTE, which this version leaves as they are. AI apps read nothing through this version.',
  noFolder:
    'This can’t be changed in this launch: TalkQTE has no folder to save settings in.',
  unread:
    'This can’t be changed just now: TalkQTE could not read this setting, so it may be on or off.',
};

/** What a kept meeting's switch and mark say. */
export const AI_APPS_CAN_READ = 'AI apps can read this meeting';
export const AI_APPS_MARK = 'AI apps can read';
/** What the switch means, under it. The program an AI app starts reads the
 * settings file by itself at every request, so when this page could not read
 * the setting, one that was on is still on. */
export const AI_APPS_MEANS = {
  on: 'AI apps can read the saved meetings you share, one by one, and no others.',
  off: 'Off. When on, AI apps can read the saved meetings you share, one by one, and no others.',
  unread:
    'When on, AI apps can read the saved meetings you share, one by one, and no others. If it was on before, they still can.',
};

/** The entry a person adds to an AI app's MCP settings. */
export function mcpEntry(executable: string) {
  // `JSON.stringify` writes the path as JSON needs it: a Windows path's
  // backslashes are doubled.
  return [
    '{',
    '  "mcpServers": {',
    '    "talkqte": {',
    `      "command": ${JSON.stringify(executable)},`,
    '      "args": ["mcp"]',
    '    }',
    '  }',
    '}',
  ].join('\n');
}

export function sharedCount(meetings: Pick<KeptSummary, 'sharedWithAiApps'>[]) {
  return meetings.filter((meeting) => meeting.sharedWithAiApps).length;
}

const OUTSIDE_THE_APP: MeetingsForAiApps = {
  on: false,
  canChange: false,
  fixed: 'unread',
};

let current: MeetingsForAiApps | null = null;
/** Counts reads and changes, so that an answer that arrives after a later
 * one is not shown. */
let asked = 0;
const listeners = new Set<() => void>();

const same = (one: MeetingsForAiApps, other: MeetingsForAiApps) =>
  one.on === other.on &&
  one.canChange === other.canChange &&
  one.fixed === other.fixed &&
  one.executable === other.executable;

function show(next: MeetingsForAiApps, request: number) {
  if (request !== asked) return;
  // The answer already shown changes nothing on the page. Every change of
  // the saved meetings asks again, and drawing Meetings again at once for
  // the same answer would take a form away before its section has seen
  // where the focus was.
  if (current && same(current, next)) return;
  current = next;
  listeners.forEach((listener) => listener());
}

/** Reads the switch again from Rust. */
export async function readMeetingsForAiApps() {
  const request = ++asked;
  if (!desktop) return show(OUTSIDE_THE_APP, request);
  try {
    show(
      await invoke<MeetingsForAiApps>('meetings_for_ai_apps_status'),
      request,
    );
  } catch {
    // Unknown is shown as off and fixed, with that as the reason: nothing is
    // offered that may fail.
    show(OUTSIDE_THE_APP, request);
  }
}

/** Turns the feature on or off. A choice that could not be saved rejects
 * with Rust's sentence, and the switch shows what the file holds. */
export async function setMeetingsForAiApps(on: boolean) {
  const request = ++asked;
  try {
    show(
      await invoke<MeetingsForAiApps>('set_meetings_for_ai_apps', { on }),
      request,
    );
  } catch (problem) {
    await readMeetingsForAiApps();
    throw problem;
  }
}

export function setKeptMeetingSharedWithAiApps(id: string, shared: boolean) {
  return invoke<KeptSummary>('set_kept_meeting_shared_with_ai_apps', {
    id,
    shared,
  });
}

function subscribe(listener: () => void) {
  listeners.add(listener);
  return () => {
    listeners.delete(listener);
  };
}

/** The switch as last read, for Settings and for Meetings: both show the
 * same answer, and a change in one is seen by the other. `null` until the
 * first answer. `reread` changes when it should be read again. */
export function useMeetingsForAiApps(reread?: unknown) {
  const status = useSyncExternalStore(subscribe, () => current);
  useEffect(() => {
    void readMeetingsForAiApps();
  }, [reread]);
  return status;
}
