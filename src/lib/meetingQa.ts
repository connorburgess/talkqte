import { invoke } from '@tauri-apps/api/core';
export type QaLine = { id: string; atMs: number; text: string };
export type SavedRef = { id: string; revision: number };
export type QaScope = {
  ticket: string;
  conversationTicket: string;
  providerName: string;
  model: string;
  lines: QaLine[];
  omitted: boolean;
  source: { kind: 'current'; session: string } | ({ kind: 'saved' } & SavedRef);
  priorPairs: number;
  omittedPairs: number;
  worstMicroUsd: number;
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
  invoke<QaAnswer>('ask_question', { ticket, question, saved: saved ?? null });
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
