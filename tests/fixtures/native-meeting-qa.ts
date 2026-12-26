// Fictional UI stand-in only. These authored answers do not establish model quality.
import type {
  QaAnswer,
  QaEntry,
  QaLine,
  QaScope,
  QaSource,
} from '../../src/lib/meetingQa';
import type { Snapshot } from '../../src/lib/types';
import * as history from './native-meeting-history';
import * as screens from './native-screens';
import { emit } from '@tauri-apps/api/event';
export const commands = [
  'question_scope',
  'question_history',
  'ask_question',
  'cancel_question',
  'open_meeting_panel',
  'selected_lines_scope',
  'ask_selected_lines',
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
/** What Rust answers for a question that was withdrawn while it was out. */
const WITHDRAWN =
  'Question cancelled, expired, or its source changed. No answer was added.';
let stale = false;
screens.onForget((ids) => {
  const uses = (used?: QaScope) =>
    !!used?.screens?.some(({ screenId }) => ids.includes(screenId));
  entries = entries.filter((entry) => !uses(entry.scope));
  if (!wholeOut) {
    stale ||= uses(scope);
    return false;
  }
  if (!uses(scope) && wholeOut.kind === 'current') return false;
  failure = WITHDRAWN;
  release?.();
  return true;
});
let next: QaAnswer = {
  answer: 'The team chose a Saturday greenhouse check.',
  insufficient: false,
  citations: ['qa-1'],
};
// Selected lines, by the rules in src-tauri/src/meeting_qa/selected.rs: the
// newest review holds the one ticket, and one question of any kind is out.
export const CHANGED =
  'The lines you selected have changed: one was edited, removed or marked as a likely echo, or another line arrived between them. Nothing was sent. Select the lines again.';
const EXPIRED =
  'This selection has expired. Nothing was sent. Review the lines again.';
const MEETING_CHANGED =
  'This saved meeting was edited or deleted, so the lines you selected can’t be used. Nothing was sent. If the meeting is still there, open it again and select the lines.';
type Pending = {
  ticket: string;
  source: QaSource;
  resolve: () => void;
  withdrawn?: boolean;
};
let plan: QaScope | undefined;
/** The question being asked: withdrawn at once, but out until it returns. */
let pending: Pending | undefined;
let wholeOut: QaSource | undefined;
let holdSelected = false;
let lingers = false;
let selectedDelay = 0;
let selectedFailure = '';
let selectedScopeFailure = '';
let selectedScopeGate: Promise<void> | undefined;
let openSelectedScope: () => void;
let returnedText: Record<string, string> = {};
let selectedAnswer: QaAnswer = {
  answer: 'You settled on 450 pounds for the orchard.',
  insufficient: false,
  citations: [],
};
/** Exactly what a real request would have held, one per dispatch. */
const sent: { question: string; lines: QaLine[] }[] = [];
const record = (source: QaSource) =>
  source.kind === 'saved' ? 'saved' : source.session;

function pick(source: QaSource, ids: string[], current: Snapshot): QaLine[] {
  let available: QaLine[];
  if (source.kind === 'saved') {
    let stored;
    try {
      stored = history.storedMeeting(source.id);
    } catch {
      throw MEETING_CHANGED;
    }
    if (stored.revision !== source.revision) throw MEETING_CHANGED;
    available = stored.transcript.flatMap(({ atMs, text, echo }, index) =>
      echo ? [] : [{ id: `saved-line-${index}`, atMs, text }],
    );
  } else {
    if (!current.live)
      throw 'Start a live session and wait for transcript lines before asking.';
    if (source.session !== current.session)
      throw 'These lines belong to an earlier session. Nothing was sent. Select lines from this session.';
    available = current.transcript
      .filter((line) => !line.partial)
      .map(({ id, atMs, text }) => ({ id, atMs, text }))
      .sort((a, b) => a.atMs - b.atMs);
  }
  if (!ids.length) throw 'Select at least one transcript line.';
  const start = available.findIndex((line) => line.id === ids[0]);
  const lines = available.slice(start, start + ids.length);
  if (start < 0 || !ids.every((id, i) => lines[i]?.id === id)) throw CHANGED;
  return lines;
}

async function selectedCommand(name: string, args: unknown, current: Snapshot) {
  if (name === 'selected_lines_scope') {
    const { source, lines: ids } = args as {
      source: QaSource;
      lines: string[];
    };
    plan = undefined;
    if (selectedScopeFailure) throw selectedScopeFailure;
    if (
      (pending && !pending.withdrawn) ||
      (wholeOut && record(wholeOut) === record(source))
    )
      throw 'An answer is already in progress.';
    const lines = pick(source, ids, current);
    const ticket = `selected-${++seq}`;
    plan = {
      ticket,
      conversationTicket: ticket,
      providerName: 'Anthropic',
      model: 'fictional-model',
      lines,
      omitted: false,
      source,
      priorPairs: 0,
      omittedPairs: 0,
      worstMicroUsd: 12_000,
      selected: true,
    };
    const prepared = structuredClone(plan);
    for (const line of prepared.lines)
      line.text = returnedText[line.id] ?? line.text;
    await selectedScopeGate;
    return prepared;
  }
  const { source, ticket, question } = args as {
    source: QaSource;
    ticket: string;
    question: string;
  };
  if (pending || wholeOut)
    throw 'The previous answer request is still closing. Wait a moment and send again.';
  const scope = plan;
  if (scope?.ticket !== ticket) throw EXPIRED;
  const now = pick(
    source,
    scope.lines.map((line) => line.id),
    current,
  );
  if (JSON.stringify(now) !== JSON.stringify(scope.lines)) throw CHANGED;
  plan = undefined;
  sent.push({ question, lines: now });
  if (selectedDelay)
    await new Promise((resolve) => setTimeout(resolve, selectedDelay));
  if (holdSelected) {
    holdSelected = false;
    const mine: Pending = { ticket, source, resolve: () => {} };
    pending = mine;
    await new Promise<void>((resolve) => {
      mine.resolve = resolve;
    });
    pending = undefined;
    if (mine.withdrawn)
      throw 'The question was cancelled, took too long or its session ended. There is no answer to show. The question may already have been sent and billed.';
  }
  if (selectedFailure) {
    const message = selectedFailure;
    selectedFailure = '';
    throw message;
  }
  return structuredClone(selectedAnswer);
}
function cancelSelected(ticket: string) {
  if (plan?.ticket === ticket) plan = undefined;
  if (pending?.ticket !== ticket) return;
  pending.withdrawn = true;
  if (!lingers) pending.resolve();
}

export async function command(name: string, args: unknown, current: Snapshot) {
  calls.push({ command: name, args: structuredClone(args) });
  if (name === 'selected_lines_scope' || name === 'ask_selected_lines')
    return selectedCommand(name, args, current);
  if (
    name === 'cancel_question' &&
    (args as { ticket: string }).ticket.startsWith('selected-')
  )
    return cancelSelected((args as { ticket: string }).ticket);
  const selected = (args as { saved?: { id: string; revision: number } })
    ?.saved;
  let stored;
  if (selected && name !== 'cancel_question') {
    stored = history.storedMeeting(selected.id);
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
    if (
      pending &&
      !pending.withdrawn &&
      record(pending.source) === (selected ? 'saved' : current.session)
    )
      throw 'An answer is already in progress.';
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
      ...screens.sent(stored ? (stored.screens ?? []) : screens.forSession()),
    };
    stale = false;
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
    if (pending)
      throw 'The previous answer request is still closing. Wait a moment and send again.';
    if (stale)
      throw 'Transcript scope changed. Review the current scope and send again.';
    const askedScope = structuredClone(scope);
    if (held) {
      wholeOut = askedScope.source;
      await new Promise<void>((resolve) => {
        release = resolve;
      });
      wholeOut = undefined;
    }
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
    selectedTest: {
      sent: typeof sent;
      /** Holds the next answer until released or cancelled. */
      hold: () => void;
      release: () => void;
      /** A cancelled request stays out until released, as a real one can. */
      linger: () => void;
      delay: (ms: number) => void;
      answer: (value: QaAnswer) => void;
      fail: (message: string) => void;
      failScope: (message: string) => void;
      /** Words Rust returns that the page does not have. */
      returnText: (value: Record<string, string>) => void;
      holdScope: () => void;
      releaseScope: () => void;
      /** What Stop or a restart does to a review nobody has sent. */
      expire: () => void;
      waitingTicket: () => string | undefined;
    };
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
window.selectedTest = {
  sent,
  hold: () => {
    holdSelected = true;
  },
  release: () => pending?.resolve(),
  linger: () => {
    lingers = true;
  },
  delay: (ms) => {
    selectedDelay = ms;
  },
  answer: (value) => {
    selectedAnswer = value;
  },
  fail: (message) => {
    selectedFailure = message;
  },
  failScope: (message) => {
    selectedScopeFailure = message;
  },
  returnText: (value) => {
    returnedText = value;
  },
  holdScope: () => {
    selectedScopeGate = new Promise<void>((resolve) => {
      openSelectedScope = resolve;
    });
  },
  releaseScope: () => {
    selectedScopeGate = undefined;
    openSelectedScope();
  },
  expire: () => {
    plan = undefined;
  },
  waitingTicket: () => plan?.ticket,
};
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
