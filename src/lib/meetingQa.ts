import { invoke } from '@tauri-apps/api/core';
import { useSyncExternalStore } from 'react';
export type QaLine = { id: string; atMs: number; text: string };
export type SavedRef = { id: string; revision: number };
export type QaSource =
  { kind: 'current'; session: string } | ({ kind: 'saved' } & SavedRef);
export type QaScope = {
  ticket: string;
  conversationTicket: string;
  providerName: string;
  model: string;
  lines: QaLine[];
  omitted: boolean;
  source: QaSource;
  /** Only the lines the person selected, never the whole transcript. */
  selected?: boolean;
  priorPairs: number;
  omittedPairs: number;
  worstMicroUsd: number;
  /** The shared screens whose text goes with the question. Absent without. */
  screens?: { id: string; screenId: string; atMs: number }[];
  /** How many older ones there was no room for. */
  screensLeftOut?: number;
};
export type QaAnswer = {
  answer: string;
  insufficient: boolean;
  citations: string[];
  /** Plain-words notes on what the checker removed or shortened. */
  checks?: string[];
};
/** Rust prefixes every answer-check failure with this (meeting_qa::UNCHECKED). */
export const UNCHECKED =
  'The answer could not be checked against the transcript';
/** Refusals the page answers itself, as Rust words them. Not recognizing one
 * only costs the extra help: its own text is still shown. */
export const IN_PROGRESS = 'An answer is already in progress.';
export const LINES_CHANGED = 'The lines you selected have changed';
export const SELECTION_EXPIRED = 'This selection has expired.';
export const MEETING_CHANGED = 'This saved meeting was edited or deleted';
/** Refusals made before anything is sent that don't say so themselves. */
export const BEFORE_SENDING = [
  IN_PROGRESS,
  'The previous answer request is still closing.',
  'Wait a moment before another question.',
  'Ask has reached its request or budget limit.',
  'Ask requires a priced model',
  'Ask a question of 1–1,000 characters.',
  "Add the selected provider's key in Settings before asking.",
  'Start a live session and wait for transcript lines before asking.',
];
/** A failure in Rust's words, always saying whether the question went out.
 * Anything unknown may have. */
export function saysIfSent(problem: unknown, reviewing = false): string {
  const text = String(problem);
  if (/nothing was sent|no request was sent|billed/i.test(text)) return text;
  if (reviewing || BEFORE_SENDING.some((known) => text.startsWith(known)))
    return `${text} Nothing was sent.`;
  return `${text} The question may already have been sent and billed.`;
}

/** Of a failure `saysIfSent` worded: whether the question may have gone out. */
export const mayBeBilled = (text: string) =>
  !/nothing was sent|no request was sent/i.test(text);

// Rust sends one question at a time, of either kind. A cancelled one still
// holds that place until its request returns, and so does its command.
type Kind = 'whole' | 'selected';
const out = new Map<symbol, Kind>();
const watchers = new Set<() => void>();
async function whileOut<T>(kind: Kind, request: () => Promise<T>): Promise<T> {
  const key = Symbol();
  out.set(key, kind);
  watchers.forEach((notify) => notify());
  try {
    return await request();
  } finally {
    out.delete(key);
    watchers.forEach((notify) => notify());
  }
}
/** Whether a question, or one of this kind, has not come back yet. */
export const isOut = (kind?: Kind) =>
  kind ? [...out.values()].includes(kind) : out.size > 0;
export const useIsOut = (kind?: Kind) =>
  useSyncExternalStore(
    (notify) => {
      watchers.add(notify);
      return () => watchers.delete(notify);
    },
    () => isOut(kind),
  );

export type QaEntry = { question: string; answer: QaAnswer; scope: QaScope };
export const questionScope = (saved?: SavedRef, resetConversation = false) =>
  invoke<QaScope>('question_scope', {
    saved: saved ?? null,
    resetConversation,
  });
export const questionHistory = (saved?: SavedRef) =>
  invoke<QaEntry[]>('question_history', { saved: saved ?? null });
export const askQuestion = (
  ticket: string,
  question: string,
  saved?: SavedRef,
) =>
  whileOut('whole', () =>
    invoke<QaAnswer>('ask_question', {
      ticket,
      question,
      saved: saved ?? null,
    }),
  );
/** Reviews exactly these lines. Sends nothing. */
export const selectedLinesScope = (source: QaSource, lines: string[]) =>
  invoke<QaScope>('selected_lines_scope', { source, lines });
/** Sends one question about the reviewed lines. */
export const askSelectedLines = (
  source: QaSource,
  ticket: string,
  question: string,
) =>
  whileOut('selected', () =>
    invoke<QaAnswer>('ask_selected_lines', { source, ticket, question }),
  );
export const cancelQuestion = (ticket: string, saved?: SavedRef) =>
  invoke<void>('cancel_question', {
    ticket,
    saved: saved ?? null,
    close: false,
  });
export const closeConversation = (
  conversationTicket: string,
  saved?: SavedRef,
) =>
  invoke<void>('cancel_question', {
    ticket: conversationTicket,
    saved: saved ?? null,
    close: true,
  });
export const openMeetingPanel = (panel: 'transcript' | 'ask') =>
  invoke<void>('open_meeting_panel', { panel });
