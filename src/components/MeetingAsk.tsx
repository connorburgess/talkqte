import {
  useCallback,
  useEffect,
  useLayoutEffect,
  useMemo,
  useRef,
  useState,
} from 'react';
import * as qa from '../lib/meetingQa';
import { dropHeldPresses, dropSecondPress } from '../lib/secondPress';
import { clockTime, type Snapshot } from '../lib/types';
import type { KeptMeeting, KeptScreen } from '../lib/meetingHistory';
import './meeting-ask.css';

type AskAnswerBlock =
  { kind: 'paragraph'; text: string } | { kind: 'list'; items: string[] };

function parseAskAnswer(text: string): AskAnswerBlock[] {
  const blocks: AskAnswerBlock[] = [];
  let paragraphLines: string[] = [];
  let listItems: string[] = [];

  const flushParagraph = () => {
    if (paragraphLines.length === 0) return;
    blocks.push({ kind: 'paragraph', text: paragraphLines.join(' ') });
    paragraphLines = [];
  };

  const flushList = () => {
    if (listItems.length === 0) return;
    blocks.push({ kind: 'list', items: listItems });
    listItems = [];
  };

  for (const raw of text.replace(/\r\n?/g, '\n').split('\n')) {
    const line = raw.trim();
    if (!line) {
      flushParagraph();
      flushList();
      continue;
    }
    const bullet = /^[-*]\s+(.+)$/.exec(line);
    if (bullet) {
      flushParagraph();
      listItems.push(bullet[1].trim());
      continue;
    }
    flushList();
    paragraphLines.push(line);
  }

  flushParagraph();
  flushList();
  return blocks;
}

export function AskAnswerBody({ text }: { text: string }) {
  const blocks = parseAskAnswer(text);
  return (
    <div className="ask-answer">
      {blocks.map((block, index) =>
        block.kind === 'list' ? (
          <ul key={`list-${index}`}>
            {block.items.map((item, itemIndex) => (
              <li key={itemIndex}>{item}</li>
            ))}
          </ul>
        ) : (
          <p key={`p-${index}`}>{block.text}</p>
        ),
      )}
    </div>
  );
}

// Compare the ticket for Send with the visible lines without refreshing it.
// A bounded view or an echo correction can break the prefix in either direction.
function preparedTiming(scope: qa.QaScope, snapshot?: Snapshot) {
  const prepared = scope.lines;
  const last = prepared.at(-1);
  if (
    !snapshot?.live ||
    !snapshot.session ||
    scope.source.kind !== 'current' ||
    scope.source.session !== snapshot.session ||
    scope.omitted ||
    !last?.id ||
    !Number.isSafeInteger(last.atMs) ||
    last.atMs < 0
  )
    return { matches: false, hint: '' };

  const lines = snapshot.transcript;
  const ids = new Set<string>();
  const intact =
    lines.length >= prepared.length &&
    lines.every((line, i) => {
      if (
        !line.id ||
        ids.has(line.id) ||
        !Number.isSafeInteger(line.atMs) ||
        line.atMs < 0 ||
        (i > 0 && line.atMs < lines[i - 1].atMs)
      )
        return false;
      ids.add(line.id);
      const sent = prepared[i];
      return sent
        ? line.id === sent.id &&
            line.atMs === sent.atMs &&
            line.text === sent.text
        : line.atMs > last.atMs;
    });
  const matches = intact && lines.length === prepared.length;
  let hint = `Last prepared line ${clockTime(last.atMs)}. `;
  if (!matches) {
    hint += intact
      ? 'Newer lines are excluded. '
      : 'The visible transcript may differ. ';
    hint += 'To update, choose “Use latest transcript”. ';
  }
  return { matches, hint };
}

// A citation can precede the last sent line. The composer's scope can
// already be newer by the time this answer arrives.
function answerTiming(scope: qa.QaScope, snapshot?: Snapshot) {
  if (
    !snapshot?.live ||
    !snapshot.session ||
    scope.source.kind !== 'current' ||
    scope.source.session !== snapshot.session ||
    scope.omitted
  )
    return null;
  const sent = scope.lines;
  const last = sent.at(-1);
  if (!last?.id || !Number.isSafeInteger(last.atMs) || last.atMs < 0)
    return null;

  // The visible transcript is bounded and echo correction can remove lines.
  // Require an intact prefix and unambiguous later speech in append order.
  const lines = snapshot.transcript;
  const newer =
    lines.length > sent.length &&
    sent.every(
      ({ id, atMs, text }, i) =>
        lines[i].id === id && lines[i].atMs === atMs && lines[i].text === text,
    ) &&
    lines.every(
      ({ id, atMs }, i) =>
        id &&
        Number.isSafeInteger(atMs) &&
        atMs >= 0 &&
        (!i || atMs >= lines[i - 1].atMs),
    ) &&
    lines.at(-1)!.atMs > last.atMs &&
    new Set(lines.map((line) => line.id)).size === lines.length;
  return (
    <>
      {' '}
      · Last line sent {clockTime(last.atMs)}
      {newer && ' · Newer lines available'}
    </>
  );
}

// A corrected line can keep its ID. Never preview or navigate by ID alone.
function verifiedSource(
  scope: qa.QaScope,
  snapshot: Snapshot | undefined,
  id: string,
) {
  if (
    !id ||
    !snapshot?.live ||
    !snapshot.session ||
    scope.source.kind !== 'current' ||
    scope.source.session !== snapshot.session
  )
    return;
  const sent = scope.lines.filter((line) => line.id === id);
  const current = snapshot.transcript.filter((line) => line.id === id);
  if (sent.length !== 1 || current.length !== 1) return;
  const line = current[0];
  if (
    Number.isSafeInteger(line.atMs) &&
    line.atMs >= 0 &&
    line.atMs === sent[0].atMs &&
    line.text === sent[0].text
  )
    return line;
}

// The transcript can lose the cited line while either button has focus.
// Keep the reader at this answer without making its unavailable link usable.
function keepAnswerFocus(source: HTMLDivElement | null) {
  if (!source) return;
  return () => {
    const focused = document.activeElement;
    if (!focused || !source.contains(focused)) return;
    const { left, top, width, height } = focused.getBoundingClientRect();
    const visible = focused.contains(
      document.elementFromPoint(left + width / 2, top + height / 2),
    );
    const group = source.closest<HTMLElement>('.ask-citations');
    const history = source.closest('.ask-history');
    queueMicrotask(() => {
      if (!history?.isConnected || document.activeElement !== document.body)
        return;
      if (group?.isConnected) {
        group.focus({ preventScroll: true });
      } else {
        // The ten-answer limit retired the entire focused exchange.
        history
          .querySelector<HTMLElement>('.ask-entry h3')
          ?.focus({ preventScroll: !visible });
      }
    });
  };
}

// Mounted only for a verified citation, keyed by answer and line. Losing
// the match unmounts the disclosure, so a restored line starts closed.
function LiveCitation({
  line,
  onCitation,
}: {
  line: qa.QaLine;
  onCitation: (id: string) => void;
}) {
  const [open, setOpen] = useState(false);
  const time = clockTime(line.atMs);
  return (
    <div className="ask-source" ref={keepAnswerFocus}>
      <button
        type="button"
        className="text-button"
        aria-expanded={open}
        onClick={() => setOpen(!open)}
      >
        {open ? 'Hide source' : 'Show source'} {time}
      </button>
      <button
        type="button"
        className="text-button"
        onClick={() => onCitation(line.id)}
      >
        Transcript {time}
      </button>
      {open && <blockquote>{line.text}</blockquote>}
    </div>
  );
}

/** A cited shared screen: opens its text here, as plain text. */
function ScreenCitation({ screen }: { screen: KeptScreen }) {
  const [open, setOpen] = useState(false);
  return (
    <div
      className="ask-source"
      ref={keepAnswerFocus}
      onKeyDown={dropHeldPresses}
    >
      <button
        type="button"
        className="text-button"
        aria-expanded={open}
        onClick={(event) => {
          dropSecondPress(event.nativeEvent);
          setOpen(!open);
        }}
      >
        {open ? 'Hide screen' : 'Show screen'} {clockTime(screen.atMs)}
      </button>
      {open && <blockquote dir="auto">{screen.text}</blockquote>}
    </div>
  );
}

const SCREEN_WITHDRAWN =
  'You removed a screen, so your question was withdrawn. It may already have been sent and billed.';

/** What Send takes along from shared screens, or null without any. */
function screensText({ screens = [], screensLeftOut = 0 }: qa.QaScope) {
  const shared = (n: number) =>
    `The text of ${n} shared ${n === 1 ? 'screen' : 'screens'}`;
  if (!screens.length)
    return screensLeftOut
      ? `${shared(screensLeftOut)} is left out for room.`
      : null;
  return screensLeftOut
    ? `${shared(screens.length)} goes with your question. ${screensLeftOut} older ${screensLeftOut === 1 ? 'one is' : 'ones are'} left out for room.`
    : `${shared(screens.length)} goes with your question.`;
}

// History can arrive before or after Send resolves. A ticket identifies
// one accepted exchange, even when the same question is asked twice.
function acceptedEntries(older: qa.QaEntry[], newer: qa.QaEntry[]) {
  const byTicket = new Map<string, qa.QaEntry>();
  for (const entry of [...older, ...newer]) {
    byTicket.set(entry.scope.ticket, entry);
  }
  return Array.from(byTicket.values()).slice(-10);
}

export function MeetingAsk({
  snapshot,
  savedMeeting,
  screens,
  removal,
  draft,
  keepDraft = false,
  onCitation,
  onViewTranscript,
  onWriteNotes,
}: {
  snapshot?: Snapshot;
  savedMeeting?: KeptMeeting;
  /** The meeting's shared screens as they are now; null if they could not be
   * read, and absent before they are or without any. */
  screens?: KeptScreen[] | null;
  /** A new object for each removal of screens from this session. */
  removal?: { withdrew: boolean };
  /** What is typed here, and whether it is out, for the page that takes this
   * one's place when the saved meeting changes. */
  draft?: {
    current: { question: string; out: boolean; caret?: [number, number] };
  };
  /** Start from `draft`: the change was a screen removed on this page. */
  keepDraft?: boolean;
  onCitation: (id: string) => void;
  onViewTranscript?: () => void;
  /** Where a whole-meeting summary is written, when that is available. */
  onWriteNotes?: () => void;
}) {
  const savedId = savedMeeting?.id;
  const savedRevision = savedMeeting?.revision;
  const saved =
    savedId !== undefined && savedRevision !== undefined
      ? { id: savedId, revision: savedRevision }
      : undefined;
  const transcript = savedMeeting
    ? savedMeeting.transcript.map((line, index) => ({
        ...line,
        id: `saved-line-${index}`,
      }))
    : (snapshot?.transcript ?? []);
  const identity = savedMeeting
    ? `saved-${savedId}-${savedRevision}`
    : `current-${snapshot?.session}`;
  const conversationTicket = useRef<string | null>(null);
  const [scope, setScope] = useState<qa.QaScope | null>(null);
  const [entries, setEntries] = useState<qa.QaEntry[]>([]);
  const [carried] = useState(() =>
    keepDraft && draft ? draft.current : { question: '', out: false },
  );
  const [question, setQuestion] = useState(carried.question);
  const [busy, setBusy] = useState(false);
  const [preparing, setPreparing] = useState(false);
  const [error, setError] = useState('');
  const [notice, setNotice] = useState('');
  const [announcement, setAnnouncement] = useState('');
  // A question about selected lines is out. Rust refuses this one meanwhile.
  const selectedOut = qa.useIsOut('selected');
  const [refusedMeanwhile, setRefusedMeanwhile] = useState(false);
  const generation = useRef(0);
  const priorStatus = useRef(snapshot?.status);
  const active = useRef<string | null>(null);
  const input = useRef<HTMLTextAreaElement>(null);
  const cancelButton = useRef<HTMLButtonElement>(null);
  const errorBox = useRef<HTMLDivElement>(null);
  // A frame can run before React mounts an error. Focus once in the
  // commit that renders the result, while its request is still current.
  const [focusRequest, requestFocus] = useState<{
    turn: number;
    target: 'input' | 'error';
  }>();
  useLayoutEffect(() => {
    if (!focusRequest || focusRequest.turn !== generation.current) return;
    const target = focusRequest.target === 'input' ? input : errorBox;
    target.current?.focus();
  }, [focusRequest]);
  const history = useRef<HTMLDivElement>(null);
  const latestEntry = useRef<HTMLElement>(null);
  const latestAnswerLabel = useRef<HTMLParagraphElement>(null);
  // The last existing answer survives both a late history load and a
  // follow-up at the ten-answer limit. Track it relative to the panel so
  // removing an earlier answer doesn't move the text being read.
  const readingPosition = useRef<{ anchor: HTMLElement; top: number } | null>(
    null,
  );
  function rememberReadingPosition() {
    const container = history.current;
    const anchor = latestEntry.current;
    const focused = document.activeElement;
    readingPosition.current =
      container &&
      anchor &&
      focused !== container &&
      container.contains(focused)
        ? {
            anchor,
            top:
              anchor.getBoundingClientRect().top -
              container.getBoundingClientRect().top,
          }
        : null;
  }
  useLayoutEffect(() => {
    const position = readingPosition.current;
    readingPosition.current = null;
    const container = history.current;
    const entry = latestEntry.current;
    if (!container || !entry || entries.length === 0) return;
    const focused = document.activeElement;
    // Focus briefly falls to body when the oldest exchange is removed.
    if (
      position &&
      container.contains(position.anchor) &&
      (focused === document.body || container.contains(focused))
    ) {
      const top =
        position.anchor.getBoundingClientRect().top -
        container.getBoundingClientRect().top;
      container.scrollTop += top - position.top;
      return;
    }
    if (focused !== container && container.contains(focused)) return;
    const containerRect = container.getBoundingClientRect();
    const entryRect = entry.getBoundingClientRect();
    const entryTop =
      container.scrollTop +
      (entryRect.top - containerRect.top - container.clientTop);
    let targetTop = entryTop;
    const answerLabel = latestAnswerLabel.current;
    if (answerLabel) {
      const answerRect = answerLabel.getBoundingClientRect();
      const answerTop =
        container.scrollTop +
        (answerRect.top - containerRect.top - container.clientTop);
      // Keep the question above the answer when compact; if a long question
      // would push the answer start too far down, align to the answer itself.
      if (answerTop - entryTop > container.clientHeight * 0.4) {
        targetTop = answerTop;
      }
    }
    container.scrollTop = Math.max(0, targetTop);
  }, [entries]);
  const refresh = useCallback(
    async (trigger: 'automatic' | 'manual' = 'automatic') => {
      const turn = generation.current;
      if (trigger === 'manual') {
        // Try again disappears and Use latest transcript becomes disabled.
        // Return to the draft now, before the listener can move on.
        input.current?.focus();
        setError('');
      }
      setPreparing(true);
      setScope(null);
      const selectedWasOut = qa.isOut('selected');
      try {
        const next = await qa.questionScope(saved);
        if (turn === generation.current) {
          conversationTicket.current = next.conversationTicket;
          setScope(next);
        }
      } catch (e) {
        if (turn !== generation.current) return;
        if (selectedWasOut && String(e).startsWith(qa.IN_PROGRESS)) {
          setRefusedMeanwhile(true);
        } else {
          setError(String(e));
          if (
            trigger === 'manual' &&
            document.activeElement === input.current
          ) {
            requestFocus({ turn, target: 'error' });
          }
        }
      } finally {
        if (turn === generation.current) setPreparing(false);
      }
    },
    [savedId, savedRevision],
  );
  useEffect(() => {
    if (!refusedMeanwhile || selectedOut) return;
    setRefusedMeanwhile(false);
    void refresh();
  }, [refusedMeanwhile, selectedOut, refresh]);
  const lineCount = transcript.length;
  useEffect(() => {
    generation.current++;
    const turn = generation.current;
    setBusy(false);
    setQuestion(carried.question);
    setEntries([]);
    setScope(null);
    setError('');
    setNotice(carried.out ? SCREEN_WITHDRAWN : '');
    setAnnouncement('');
    void qa
      .questionHistory(saved)
      .then((value) => {
        if (turn === generation.current && value.length) {
          rememberReadingPosition();
          setEntries((current) => acceptedEntries(value, current));
        }
      })
      .catch(() => {});
    return () => {
      generation.current++;
      const ticket = conversationTicket.current;
      if (ticket) void qa.closeConversation(ticket, saved).catch(() => {});
      conversationTicket.current = null;
      active.current = null;
    };
  }, [identity]);
  const hasLines = lineCount > 0;
  useEffect(() => {
    if (!hasLines) {
      setScope(null);
      setPreparing(false);
      return;
    }
    void refresh();
  }, [hasLines, identity, refresh]);
  useEffect(() => {
    const previous = priorStatus.current;
    priorStatus.current = snapshot?.status;
    if (
      savedMeeting ||
      previous === snapshot?.status ||
      snapshot?.status !== 'ended'
    )
      return;
    // Stop retires the pending answer, not accepted conversational history.
    generation.current++;
    const ticket = active.current;
    active.current = null;
    setBusy(false);
    if (ticket) {
      if (cancelButton.current === document.activeElement) {
        requestFocus({ turn: generation.current, target: 'input' });
      }
      setNotice(
        'Meeting ended. Ask stopped waiting. A request already sent may still be billed.',
      );
      void qa.cancelQuestion(ticket).catch(() => {});
    }
    void refresh();
  }, [snapshot?.status, savedId, refresh]);
  useEffect(() => {
    if (draft) draft.current = { question, out: busy };
  }, [draft, question, busy]);
  // Someone typing here when the page is replaced goes on typing.
  useLayoutEffect(() => {
    const field = input.current;
    if (!draft || !field) return;
    const { caret } = draft.current;
    if (keepDraft && caret) {
      field.focus({ preventScroll: true });
      field.setSelectionRange(...caret);
    }
    return () => {
      const { question, out } = draft.current;
      draft.current = { question, out };
      if (document.activeElement === field)
        draft.current.caret = [field.selectionStart, field.selectionEnd];
    };
  }, []);
  // Rust has let go of the reviewed question if it had the removed screen.
  const handledRemoval = useRef(removal);
  useEffect(() => {
    if (!removal || handledRemoval.current === removal) return;
    handledRemoval.current = removal;
    if (removal.withdrew) {
      generation.current++;
      active.current = null;
      setBusy(false);
      setError('');
      setAnnouncement('');
      setNotice(SCREEN_WITHDRAWN);
    } else if (active.current) return; // Reviewed again once it is answered.
    void refresh();
  }, [removal, refresh]);
  function showRequestError(turn: number, reason: unknown) {
    setError(String(reason));
    // The alert still announces the failure if the person has moved on.
    const focused = document.activeElement;
    if (
      focused &&
      (focused === input.current || focused === cancelButton.current)
    ) {
      requestFocus({ turn, target: 'error' });
    }
  }
  async function send() {
    if (!scope || busy || selectedOut || !question.trim()) return;
    const turn = generation.current;
    const sent = question.trim();
    active.current = scope.ticket;
    // Send becomes disabled. Keep keyboard navigation beside Cancel answer.
    input.current?.focus();
    setBusy(true);
    setError('');
    setNotice('');
    setAnnouncement('');
    try {
      const answer = await qa.askQuestion(scope.ticket, sent, saved);
      if (turn !== generation.current) return;
      rememberReadingPosition();
      setEntries((old) =>
        acceptedEntries(old, [{ question: sent, answer, scope }]),
      );
      setQuestion('');
      setAnnouncement('Answer ready. Check the model answer and its sources.');
      if (cancelButton.current === document.activeElement) {
        requestFocus({ turn, target: 'input' });
      }
    } catch (e) {
      if (turn === generation.current) {
        setAnnouncement('');
        showRequestError(turn, e);
      }
    } finally {
      if (turn === generation.current) {
        active.current = null;
        setBusy(false);
        void refresh();
      }
    }
  }
  async function clearConversation() {
    if (busy) return;
    generation.current++;
    const turn = generation.current;
    setPreparing(true);
    setScope(null);
    setEntries([]);
    setError('');
    setNotice('');
    setAnnouncement('');
    try {
      const next = await qa.questionScope(saved, true);
      if (turn !== generation.current) return;
      setScope(next);
      conversationTicket.current = next.conversationTicket;
      setNotice('Conversation cleared. Ask budget allowances are unchanged.');
      requestFocus({ turn, target: 'input' });
    } catch (e) {
      if (turn === generation.current) {
        setError(String(e));
        requestFocus({ turn, target: 'error' });
      }
    } finally {
      if (turn === generation.current) setPreparing(false);
    }
  }
  async function cancel() {
    const token = active.current;
    if (!token) return;
    const turn = ++generation.current;
    active.current = null;
    // The sent ticket is spent. Allow edits, but require a fresh scope to retry.
    setScope(null);
    setPreparing(true);
    setBusy(false);
    requestFocus({ turn, target: 'input' });
    setAnnouncement('');
    setError('');
    try {
      await qa.cancelQuestion(token, saved);
      if (turn !== generation.current) return;
      setNotice('Stopped waiting. A request already sent may still be billed.');
    } catch (e) {
      if (turn !== generation.current) return;
      showRequestError(turn, e);
    }
    void refresh();
  }
  const first = scope?.lines[0],
    last = scope?.lines.at(-1);
  const scopeCount = scope?.lines.length ?? 0;
  const timing = useMemo(
    () => (scope && !savedMeeting ? preparedTiming(scope, snapshot) : null),
    [scope, savedMeeting, snapshot],
  );
  const unchecked = error.startsWith(qa.UNCHECKED);
  const isLiveRunning = snapshot?.live && snapshot.status === 'running';

  if (lineCount === 0 && entries.length === 0) {
    return (
      <section className="meeting-ask is-empty" aria-labelledby="ask-heading">
        <div className="ask-empty">
          <h2 id="ask-heading">
            {savedMeeting
              ? 'No transcript in this saved meeting'
              : isLiveRunning
                ? 'Waiting for transcript lines'
                : 'Ask after the conversation starts'}
          </h2>
          <p className="muted">Opening Ask sends nothing.</p>
          {isLiveRunning && onViewTranscript && (
            <button
              type="button"
              className="text-button"
              onClick={onViewTranscript}
            >
              View transcript
            </button>
          )}
        </div>
        <div role="status" aria-live="polite" className="visually-hidden">
          {error}
        </div>
      </section>
    );
  }

  return (
    <section className="meeting-ask" aria-labelledby="ask-heading">
      <div className="ask-header">
        <h2 id="ask-heading">Ask about this meeting</h2>
        {onViewTranscript && (
          <button
            type="button"
            className="text-button"
            onClick={onViewTranscript}
          >
            View transcript
          </button>
        )}
      </div>
      {entries.length > 0 && (
        <div
          className="ask-history"
          aria-label="Question and answer history"
          ref={history}
        >
          {entries.map((entry, index) => {
            const isLatest = index === entries.length - 1;
            return (
              <article
                className="ask-entry"
                key={entry.scope.ticket}
                ref={isLatest ? latestEntry : undefined}
              >
                <h3 tabIndex={-1}>{entry.question}</h3>
                <p
                  className="ask-answer-label"
                  ref={isLatest ? latestAnswerLabel : undefined}
                >
                  Model answer
                  {entry.answer.insufficient ? ' · insufficient evidence' : ''}
                  {!savedMeeting && answerTiming(entry.scope, snapshot)}
                </p>
                <AskAnswerBody text={entry.answer.answer} />
                {entry.answer.checks?.map((check) => (
                  <p className="ask-check" key={check}>
                    {check}
                  </p>
                ))}
                <div
                  ref={keepAnswerFocus}
                  className="ask-citations"
                  role="group"
                  aria-label="Answer sources"
                  tabIndex={-1}
                >
                  {entry.answer.citations.map((id) => {
                    const shown = entry.scope.screens?.find(
                      (screen) => screen.id === id,
                    );
                    if (shown) {
                      const kept = screens?.find(
                        (screen) => screen.id === shown.screenId,
                      );
                      return kept ? (
                        <ScreenCitation key={id} screen={kept} />
                      ) : (
                        <button
                          type="button"
                          key={id}
                          className="text-button"
                          disabled
                        >
                          Screen {clockTime(shown.atMs)}
                          {screens && ' · no longer kept'}
                          {screens === null && ' · unavailable'}
                        </button>
                      );
                    }
                    const line = entry.scope.lines.find(
                      (value) => value.id === id,
                    );
                    if (!savedMeeting) {
                      const source = verifiedSource(entry.scope, snapshot, id);
                      return source ? (
                        <LiveCitation
                          key={id}
                          line={source}
                          onCitation={onCitation}
                        />
                      ) : (
                        <button
                          type="button"
                          key={id}
                          className="text-button"
                          disabled
                        >
                          Transcript {line && clockTime(line.atMs)} ·
                          unavailable
                        </button>
                      );
                    }
                    const available = transcript.some(
                      (value) => value.id === id,
                    );
                    return (
                      line && (
                        <button
                          type="button"
                          className="text-button"
                          key={id}
                          disabled={!available}
                          title={
                            available
                              ? line.text
                              : 'This line is no longer in the current transcript'
                          }
                          onClick={() => onCitation(id)}
                        >
                          Transcript {clockTime(line.atMs)}
                          {!available && ' · unavailable'}
                        </button>
                      )
                    );
                  })}
                </div>
              </article>
            );
          })}
        </div>
      )}
      <form
        onSubmit={(event) => {
          event.preventDefault();
          void send();
        }}
      >
        <label htmlFor="ask-question" className="visually-hidden">
          Your question
        </label>
        <textarea
          ref={input}
          id="ask-question"
          value={question}
          maxLength={2000}
          rows={2}
          readOnly={busy}
          placeholder="Ask about this meeting, or follow up…"
          onChange={(event) =>
            setQuestion(Array.from(event.target.value).slice(0, 1000).join(''))
          }
          onKeyDown={(event) => {
            if (
              event.key === 'Enter' &&
              (event.metaKey || event.ctrlKey) &&
              !event.nativeEvent.isComposing
            ) {
              event.preventDefault();
              if (!event.repeat) void send();
            }
          }}
        />
        <div className="ask-actions">
          <button
            className="primary-button"
            type="submit"
            onKeyDown={(event) => {
              if (event.key === 'Enter' && event.repeat) event.preventDefault();
            }}
            disabled={
              !scope || preparing || busy || selectedOut || !question.trim()
            }
            aria-describedby={scope ? 'ask-scope' : undefined}
          >
            {busy ? 'Answering…' : 'Send'}
          </button>
          {busy ? (
            <button
              ref={cancelButton}
              className="secondary-button"
              type="button"
              onClick={() => void cancel()}
            >
              Cancel answer
            </button>
          ) : (
            !savedMeeting && (
              <button
                className="text-button"
                type="button"
                disabled={preparing}
                onClick={() => void refresh('manual')}
              >
                {preparing ? 'Updating…' : 'Use latest transcript'}
              </button>
            )
          )}
          {entries.length > 0 && !busy && (
            <button
              type="button"
              className="text-button"
              onClick={() =>
                void clearConversation().catch((e) => setError(String(e)))
              }
            >
              Clear conversation
            </button>
          )}
          {question.length > 0 && (
            <span className="muted ask-char-count">
              {Array.from(question).length}/1,000
            </span>
          )}
        </div>
        {error && (
          <div ref={errorBox} tabIndex={-1} role="alert" className="ask-error">
            <p>{error}</p>
            {unchecked && (
              <p className="ask-error-help">
                Only answers that point to{' '}
                {scope?.screens
                  ? 'lines of this transcript or its shared screens'
                  : 'lines of this transcript'}{' '}
                are shown. Ask again, or ask about one part of the meeting.
                {onWriteNotes &&
                  ' For a summary of the whole meeting, write meeting notes.'}
              </p>
            )}
            {unchecked && onWriteNotes && (
              <div className="ask-actions">
                <button
                  type="button"
                  className="secondary-button"
                  onClick={onWriteNotes}
                >
                  Write meeting notes
                </button>
              </div>
            )}
            {!scope && !busy && (
              <div className="ask-actions">
                <button
                  type="button"
                  className="secondary-button"
                  disabled={preparing}
                  onClick={() => void refresh('manual')}
                >
                  {preparing ? 'Checking…' : 'Try again'}
                </button>
              </div>
            )}
          </div>
        )}
        {/* Keep one live region mounted through the entire request. */}
        <p
          role="status"
          aria-live="polite"
          className={
            busy || selectedOut || notice ? 'ask-notice' : 'visually-hidden'
          }
        >
          {busy
            ? 'Waiting for a model answer. You can cancel.'
            : selectedOut
              ? 'A question about selected lines is still in progress. You can send when it ends, within about 30 seconds.'
              : notice || announcement}
        </p>
        {scope && first && last && (
          <div className="ask-scope" id="ask-scope">
            <p>
              Send to {scope.providerName} · {scope.model}.{' '}
              {timing && !timing.matches
                ? `Prepared ${scopeCount} transcript `
                : `Uses all ${scopeCount} available transcript `}
              {scopeCount === 1 ? 'line' : 'lines'} from{' '}
              {savedMeeting ? 'this saved meeting' : 'this session'}, plus{' '}
              {scope.priorPairs} prior{' '}
              {scope.priorPairs === 1 ? 'exchange' : 'exchanges'}.{' '}
              {timing?.hint}Model answers can be wrong.
            </p>
            {screensText(scope) && <p>{screensText(scope)}</p>}
            <details className="ask-scope-disclosure">
              <summary>Transcript scope and cost</summary>
              <dl className="ask-scope-meta">
                <div>
                  <dt>Transcript range</dt>
                  <dd>
                    {clockTime(first.atMs)}–{clockTime(last.atMs)}. No tail-only
                    fallback.
                  </dd>
                </div>
                <div>
                  <dt>Estimated max</dt>
                  <dd>
                    ${(scope.worstMicroUsd / 1000000).toFixed(3)} for this
                    question (estimate, not a billing guarantee)
                  </dd>
                </div>
                <div>
                  <dt>Prior exchanges</dt>
                  <dd>
                    Up to 3 accepted pairs (12 KiB max). {scope.omittedPairs}{' '}
                    earlier{' '}
                    {scope.omittedPairs === 1 ? 'exchange is' : 'exchanges are'}{' '}
                    excluded.
                  </dd>
                </div>
                <div>
                  <dt>Allowance</dt>
                  <dd>
                    20 sends and $5 cumulative worst-case estimate.{' '}
                    {savedMeeting
                      ? 'Spans all saved meetings until the app restarts.'
                      : 'Resets only with a new session.'}
                  </dd>
                </div>
              </dl>
              <p>
                The complete serialized request must fit 512 KiB and its cost
                limit. Missing or incorrect transcription is not recovered.
                Prior model answers help interpret follow-ups; only transcript
                lines {scope.screens && 'and shared screens '}are evidence. No
                saved notes, imported context or other meetings are sent.
              </p>
              <p>
                Provider retention follows your provider account terms. Sending
                authorizes this question separately from automatic cues.
                Navigation and clearing chat do not reset the allowance.
                Questions and answers stay in memory and are not added to the
                transcript, saved meetings or exports.
              </p>
            </details>
          </div>
        )}
      </form>
    </section>
  );
}
