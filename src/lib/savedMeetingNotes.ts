import { invoke } from '@tauri-apps/api/core';
import type { KeptMeeting } from './meetingHistory';
import type { MeetingNotesDraft, MeetingNotesPlan } from './meetingNotes';
export interface SavedNotesSource {
  id: string;
  revision: number;
}
export interface SavedNotesPlan {
  source: SavedNotesSource;
  title: string;
  ticket: string;
  plan: MeetingNotesPlan;
  usage: {
    sentAttempts: number;
    reservedMicroUsd: number;
    unpriced: boolean;
    pending: boolean;
  };
  transcriptCut: boolean | null;
}
export interface SavedNotesDraft {
  source: SavedNotesSource;
  ticket: string;
  providerName: string;
  model: string;
  draft: MeetingNotesDraft;
}
export const planSavedNotes = (
  source: SavedNotesSource,
  includeNotes: boolean,
) => invoke<SavedNotesPlan>('saved_notes_plan', { source, includeNotes });
export const writeSavedNotes = (source: SavedNotesSource, ticket: string) =>
  invoke<SavedNotesDraft>('write_saved_notes', { source, ticket });
export const cancelSavedNotes = (ticket: string) =>
  invoke<void>('cancel_saved_notes', { ticket });
export const replaceSavedNotes = (
  source: SavedNotesSource,
  ticket: string,
  markdown: string,
) => invoke<KeptMeeting>('replace_saved_notes', { source, ticket, markdown });
