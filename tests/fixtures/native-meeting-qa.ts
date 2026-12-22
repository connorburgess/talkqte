// Fictional UI stand-in only. These authored answers do not establish model quality.
import type { QaAnswer, QaEntry, QaScope } from '../../src/lib/meetingQa';
import type { Snapshot } from '../../src/lib/types';
import * as history from './native-meeting-history';
import { emit } from '@tauri-apps/api/event';
export const commands = [
  'question_scope',
  'question_history',
  'ask_question',
  'cancel_question',
  'open_meeting_panel',
];
export const calls: { command: string; args: unknown }[] = [];
let entries: QaEntry[] = [];
let seq = 0;
let conversationTicket: string | undefined;
let scope: QaScope;
let bound = '';
let scopeError = '';
let held = false;
let release: (() => void) | undefined;
let historyGate: Promise<void> | undefined;
let captureHistory: () => void;
let releaseHistory: () => void;
let delayScope = false;
let releaseScope: (error?: string) => void;
let delayCancel = false;
let finishCancel: (error?: string) => void;
let failure = '';
let next: QaAnswer = {
  answer: 'The team chose a Saturday greenhouse check.',
  insufficient: false,
  citations: ['qa-1'],
};
export async function command(name: string, args: unknown, current: Snapshot) {
  calls.push({ command: name, args: structuredClone(args) });
  const selected = (args as { saved?: { id: string; revision: number } })
    ?.saved;
  let stored;
  if (selected && name !== 'cancel_question') {
    stored = history.command(
      'open_kept_meeting',
      { id: selected.id },
      () => current,
      () => 1,
    ) as import('../../src/lib/meetingHistory').KeptMeeting;
    if (stored.revision !== selected.revision)
      throw 'The selected saved meeting changed. Reopen it before asking.';
  }
  if ((args as { resetConversation?: boolean })?.resetConversation) {
    entries = [];
    conversationTicket = undefined;
  }

  const key = selected
    ? `${selected.id}-${selected.revision}`
    : `current-${current.session}`;
  if (name === 'question_scope') {
    if (scopeError) throw scopeError;
    if (bound !== key) {
      entries = [];
      bound = key;
      conversationTicket = undefined;
    }
    // Match saved_lines: filter echoes after assigning raw transcript IDs.
    const lines = stored
      ? stored.transcript.flatMap(({ atMs, text, echo }, index) =>
          echo ? [] : [{ id: `saved-line-${index}`, atMs, text }],
        )
      : current.transcript.map(({ id, atMs, text }) => ({ id, atMs, text }));
    if ((!stored && !current.live) || !lines.length)
      throw 'Wait for transcript lines before asking a question.';
    conversationTicket ??= `conversation-${seq + 1}`;
    scope = {
      conversationTicket,
      ticket: `synthetic-${++seq}`,
      providerName: 'Anthropic',
      model: 'fictional-model',
      lines,
      omitted: false,
      source: selected
        ? { kind: 'saved', ...selected }
        : { kind: 'current', session: current.session },
      priorPairs: Math.min(3, entries.length),
      omittedPairs: Math.max(0, entries.length - 3),
      worstMicroUsd: 12000,
    };
    const prepared = structuredClone(scope);
    if (delayScope) {
      delayScope = false;
      await new Promise<void>((resolve, reject) => {
        releaseScope = (error) => (error ? reject(error) : resolve());
      });
    }
    return prepared;
  }
  if (name === 'question_history') {
    const read = () => (bound === key ? structuredClone(entries) : []);
    let snapshot = read();
    if (historyGate) {
      captureHistory = () => {
        snapshot = read();
      };
      await historyGate;
    }
    return snapshot;
  }
  if (name === 'cancel_question') {
    if (
      (args as { close?: boolean })?.close &&
      conversationTicket === (args as { ticket: string }).ticket
    ) {
      entries = [];
      conversationTicket = undefined;
    }
    failure = held ? 'Question cancelled.' : '';
    release?.();
    // Delay only the explicit reply, never navigation cleanup.
    if (delayCancel && !(args as { close: boolean }).close) {
      delayCancel = false;
      await new Promise<void>((resolve, reject) => {
        finishCancel = (error) => (error ? reject(error) : resolve());
      });
    }
    return;
  }
  if (name === 'open_meeting_panel') return;
  if (name === 'ask_question') {
    const askedScope = structuredClone(scope);
    if (held)
      await new Promise<void>((resolve) => {
        release = resolve;
      });
    held = false;
    if (failure) {
      const message = failure;
      failure = '';
      throw message;
    }
    const { question } = args as { question: string };
    const answer = structuredClone(next);
    entries.push({ question, answer, scope: askedScope });
    return answer;
  }
}
declare global {
  interface Window {
    qaTest: {
      calls: typeof calls;
      openPanel: (panel: 'transcript' | 'ask') => Promise<void>;
      holdHistory: () => void;
      captureHistory: () => void;
      releaseHistory: () => void;
      holdScope: () => void;
      releaseScope: (error?: string) => void;
      holdCancel: () => void;
      finishCancel: (error?: string) => void;
      hold: () => void;
      release: () => void;
      fail: (message: string) => void;
      answer: (value: QaAnswer) => void;
      scopeError: (message: string) => void;
    };
  }
}
window.qaTest = {
  scopeError: (message) => {
    scopeError = message;
  },
  calls,
  openPanel: (panel) => emit('meeting:open-panel', panel),
  holdHistory: () => {
    historyGate = new Promise<void>((resolve) => {
      releaseHistory = resolve;
    });
  },
  captureHistory: () => captureHistory(),
  releaseHistory: () => {
    historyGate = undefined;
    releaseHistory();
  },
  holdScope: () => {
    delayScope = true;
  },
  releaseScope: (error) => releaseScope(error),
  holdCancel: () => {
    delayCancel = true;
  },
  finishCancel: (error) => finishCancel(error),
  hold: () => {
    held = true;
  },
  release: () => release?.(),
  fail: (message) => {
    failure = message;
  },
  answer: (value) => {
    next = value;
  },
};
