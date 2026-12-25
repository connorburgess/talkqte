import { invoke } from '@tauri-apps/api/core';
import { desktop } from './bridge';
import type { CueProvider } from './providerKeys';

/** Where this session's model-written notes stand (Rust's `Phase`). */
export type MeetingNotesPhase =
  'none' | 'writing' | 'draft' | 'failed' | 'kept' | 'discarded' | 'deleted';

/** What a notes request would send and cost; counts only, never content. */
export interface MeetingNotesPlan {
  transcriptLines: number;
  minutes: number;
  /** Present only when the person chose to include their notes. */
  noteLines?: number;
  kilobytes: number;
  provider?: CueProvider;
  providerName?: string;
  model: string;
  customModel?: boolean;
  likelyMicroUsd?: number | null;
  worstMicroUsd?: number | null;
  spendCapMicroUsd?: number | null;
  destination: string;
  /** This session's cue spend with the same provider, when there was any. */
  cueSpentMicroUsd?: number;
  /** Names exactly what would be sent; the request must match it. */
  fingerprint: string;
  /** Set while the chosen model is a retired one: what it was, what is used
   * instead and its price. Rust sends nothing until it is answered. */
  modelNotice?: string;
  retry?: boolean;
  priorReservedMicroUsd?: number;
}

export interface CitedLine {
  /** Original transcript segment within the current session only. */
  segmentId?: string;
  /** Position only within the exact frozen saved ID/revision. */
  sourceIndex?: number;
  /** "transcript 03:41" or "your notes line 3". */
  label: string;
  text: string;
}

export interface CheckItem {
  section: 'summary' | 'decisions' | 'actions' | 'openQuestions';
  text: string;
  owner?: string;
  due?: string;
  sources: CitedLine[];
  /** Cut at a sentence end to fit the length limit; marked in the notes. */
  shortened?: boolean;
}

export interface MeetingNotesDraft {
  markdown: string;
  items: CheckItem[];
  /** Absent when the API did not report the cost or a custom model was used. */
  spentMicroUsd?: number | null;
  providerName?: string;
  customModel?: boolean;
  /** In plain words, items the checks left out or shortened; absent when
   * every item passed as written. */
  notice?: string;
}

export interface MeetingNotesResult {
  retryAvailable?: boolean;
  draft?: MeetingNotesDraft;
  failure?: string;
  kept?: string;
  spentMicroUsd?: number | null;
  providerName?: string;
  customModel?: boolean;
}

export interface NotesModelOption {
  id: string;
  label: string;
  cost: string;
}

/** The models the app lists for Anthropic notes, most careful first. */
export const notesModels: readonly NotesModelOption[] = [
  {
    id: 'claude-opus-5-5',
    label: 'Most careful (default)',
    cost: 'highest cost',
  },
  { id: 'claude-sonnet-5-5', label: 'Balanced', cost: 'about half the cost' },
  {
    id: 'claude-haiku-5-5',
    label: 'Quickest',
    cost: 'lowest cost, least careful',
  },
];

export const notesModelsByProvider: Record<
  CueProvider,
  readonly NotesModelOption[]
> = {
  anthropic: notesModels,
  openai: [
    { id: 'gpt-6.2-sol', label: 'Balanced (default)', cost: 'medium cost' },
    { id: 'gpt-6.3-astra', label: 'Most careful', cost: 'highest cost' },
    {
      id: 'gpt-6-luna',
      label: 'Quickest',
      cost: 'lowest cost, least careful',
    },
  ],
  gemini: [
    {
      id: 'gemini-helium',
      label: 'Balanced (default)',
      cost: 'medium cost',
    },
    { id: 'gemini-4-carbon', label: 'Most careful', cost: 'highest cost' },
    {
      id: 'gemini-3.5-flash-lite',
      label: 'Quickest',
      cost: 'lowest cost, least careful',
    },
  ],
};

export function notesModelsFor(
  provider: CueProvider,
): readonly NotesModelOption[] {
  return notesModelsByProvider[provider] ?? notesModels;
}

// The browser preview never has a live session, so it never writes notes.
const unavailable = () =>
  Promise.reject(
    new Error(
      'The browser preview cannot write meeting notes. Nothing was sent.',
    ),
  );

export function meetingNotesPlan(includeNotes: boolean, retry = false) {
  if (!desktop) return unavailable();
  return invoke<MeetingNotesPlan>('meeting_notes_plan', {
    includeNotes,
    retry,
  });
}

/** Sends this meeting's one request, only if what would be sent still
 * matches the confirmed plan; resolves when the notes are checked. */
export function writeMeetingNotes(
  includeNotes: boolean,
  fingerprint: string,
  retry = false,
) {
  if (!desktop) return unavailable();
  return invoke<MeetingNotesDraft>('write_meeting_notes', {
    includeNotes,
    fingerprint,
    retry,
  });
}

/** The refusal Rust sends when the input changed after the plan. */
export const planChanged = 'What would be sent has changed since you looked';

export function cancelMeetingNotes() {
  if (!desktop) return Promise.resolve();
  return invoke<void>('cancel_meeting_notes');
}

export function meetingNotesResult() {
  if (!desktop) return unavailable();
  return invoke<MeetingNotesResult>('meeting_notes_result');
}

export function keepMeetingNotes(markdown: string) {
  if (!desktop) return unavailable();
  return invoke<void>('keep_meeting_notes', { markdown });
}

export function discardMeetingNotes() {
  if (!desktop) return unavailable();
  return invoke<void>('discard_meeting_notes');
}

let previewModel: string = notesModels[0].id;

export function meetingNotesModel(): Promise<string> {
  if (!desktop) return Promise.resolve(previewModel);
  return invoke<string>('meeting_notes_model');
}

export function setMeetingNotesModel(model: string): Promise<string> {
  if (!desktop) {
    previewModel = model;
    return Promise.resolve(previewModel);
  }
  return invoke<string>('set_meeting_notes_model', { model });
}

export const dollars = (microUsd: number) =>
  `$${(microUsd / 1_000_000).toFixed(2)}`;

/** An estimate too small to round to a cent says so instead of $0.00. */
export const likelyDollars = (microUsd: number) =>
  microUsd > 0 && microUsd < 5_000 ? 'under $0.01' : dollars(microUsd);

/** The highest cost, rounded up so the figure is never below it. */
export const mostDollars = (microUsd: number) =>
  dollars(Math.ceil(microUsd / 10_000) * 10_000);

/** The model and cost shown beside Generate notes, before anything is sent. */
export function notesCostLine(plan: MeetingNotesPlan): string {
  return plan.likelyMicroUsd == null || plan.worstMicroUsd == null
    ? `Uses ${plan.model}. Cost unknown: TalkQTE has no price for this model.`
    : `Uses ${plan.model}. Likely ${likelyDollars(plan.likelyMicroUsd)}, at most ${mostDollars(plan.worstMicroUsd)} (estimates).`;
}
