import {
  useEffect,
  useId,
  useLayoutEffect,
  useRef,
  useState,
  type MouseEvent,
  type UIEvent,
} from 'react';
import * as qa from '../lib/meetingQa';
import { dropSecondPress, settle } from '../lib/secondPress';
import {
  readPlace,
  scrollerOf,
  type TranscriptPlace,
} from '../lib/transcriptPlace';
import { clockTime } from '../lib/types';
import { AskAnswerBody } from './MeetingAsk';
import {
  lineCount,
  SelectLines,
  timeRange,
  type LineSelection,
  type TranscriptRow,
} from './SelectLines';
import './selected-lines.css';

export type { TranscriptRow };
/** Where to put the person back in the transcript. */
export interface Leaving {
  place?: TranscriptPlace;
  line?: string;
}
/** A refusal: nothing was sent. */
type Problem = { text: string; lines?: 'changed' };
/** What became of a question that may have been sent, so may be billed. */
type Earlier = { text: string; failed?: boolean };
type Answered = { key: string; question: string; answer: qa.QaAnswer };

/** Long enough that a double press can't send again after a quick failure. */
const SEND_AGAIN_MS = 500;
const NONE: LineSelection = { lines: [] };
const sameLines = (a: qa.QaLine[], b: qa.QaLine[]) =>
  a.length === b.length &&
  a.every(
    (line, i) =>
      line.id === b[i].id && line.atMs === b[i].atMs && line.text === b[i].text,
  );
/** The most it can cost, never rounded down. */
const dollars = (micro: number) => (Math.ceil(micro / 10_000) / 100).toFixed(2);

/** Asks about only the lines a person selects. It takes the transcript's
 * place: first the lines, then what Rust will send and the question. Nothing
 * here is kept once it closes, and ordinary Ask never sees any of it. */
export function SelectedLinesAsk({
  source,
  rows,
  rowElement,
  ended = false,
  place,
  onClose,
}: {
  /** The live session, or this exact revision of a saved meeting. */
  source: qa.QaSource;
  rows: TranscriptRow[];
  /** The element ID a line has in the transcript, reused by the list. */
  rowElement: (id: string) => string;
  ended?: boolean;
  place?: TranscriptPlace;
  onClose: (leaving: Leaving) => void;
}) {
  const id = useId();
  const root = useRef<HTMLElement>(null);
  const input = useRef<HTMLTextAreaElement>(null);
  const cancelButton = useRef<HTMLButtonElement>(null);
  const problemBox = useRef<HTMLDivElement>(null);
  const linesBox = useRef<HTMLOListElement>(null);
  const [selection, setSelection] = useState(NONE);
  const [reviewing, setReviewing] = useState(false);
  /** What Rust returned for review, and the names the page has for it. */
  const [scope, setScope] = useState<qa.QaScope | null>(null);
  const [names, setNames] = useState<Map<string, string>>(new Map());
  /** Good for one Send. Rust prepares another after each. */
  const [ticket, setTicket] = useState<string | null>(null);
  const [question, setQuestion] = useState('');
  const [busy, setBusy] = useState(false);
  const [problem, setProblem] = useState<Problem | null>(null);
  /** Reviewing the lines again failed: wait for the person. */
  const [stuck, setStuck] = useState(false);
  /** Kept until the next Send, whatever happens to the lines or the call. */
  const [earlier, setEarlier] = useState<Earlier | null>(null);
  /** Said to a screen reader only: the page shows it already. */
  const [said, setSaid] = useState('');
  const [entries, setEntries] = useState<Answered[]>([]);
  const [marked, setMarked] = useState<string | null>(null);
  const anyOut = qa.useIsOut();
  const listPlace = useRef(place);
  /** Answers and reviews of an earlier turn are dropped. */
  const turn = useRef(0);
  /** The ticket Rust holds for this panel, waiting or being asked. */
  const held = useRef<string | null>(null);
  const sending = useRef(false);
  const lastSend = useRef(-Infinity);
  const sourceKey = JSON.stringify(source);
  const now = useRef(source);
  now.current = source;

  const scroller = () => scrollerOf(root.current);
  /** Where the list is now. */
  const listed = () =>
    readPlace(
      root.current?.querySelectorAll('[role="option"]') ?? [],
      scroller(),
    );
  const [focusOn, setFocusOn] = useState<{
    on: 'question' | 'problem';
  } | null>(null);
  useLayoutEffect(() => {
    if (!focusOn) return;
    (focusOn.on === 'question' ? input : problemBox).current?.focus();
  }, [focusOn]);
  const focused = (...boxes: (HTMLElement | null)[]) =>
    boxes.includes(document.activeElement as HTMLElement);
  // A pressed button that is then disabled, as Review is while the lines are
  // checked, keeps focus in Chromium but gets no keys, and focus soon drops
  // to the body. Focus moves to the panel instead, so Escape still works.
  useLayoutEffect(() => {
    const active = document.activeElement;
    if (
      active instanceof HTMLButtonElement &&
      active.disabled &&
      root.current?.contains(active)
    )
      root.current.focus();
  });

  function cancelHeld() {
    const token = held.current;
    held.current = null;
    if (!token) return Promise.resolve();
    const from = now.current;
    return qa.cancelQuestion(
      token,
      from.kind === 'saved'
        ? { id: from.id, revision: from.revision }
        : undefined,
    );
  }
  /** Rust's review of these lines, unless this turn is over by then. */
  async function review(ids: string[]) {
    const mine = turn.current;
    const next = await qa
      .selectedLinesScope(now.current, ids)
      .catch((error: unknown) => {
        if (mine !== turn.current) return null;
        throw error;
      });
    if (!next) return null;
    if (mine !== turn.current) {
      // It arrived after closing. Nobody will use it.
      const { source } = next;
      void qa
        .cancelQuestion(
          next.ticket,
          source.kind === 'saved'
            ? { id: source.id, revision: source.revision }
            : undefined,
        )
        .catch(() => {});
      return null;
    }
    held.current = next.ticket;
    return next;
  }
  useEffect(
    () => () => {
      turn.current++;
      void cancelHeld().catch(() => {});
    },
    [],
  );

  async function reviewSelection() {
    if (reviewing || !selection.lines.length) return;
    const mine = ++turn.current;
    const ids = selection.lines.map((line) => line.id);
    setReviewing(true);
    setProblem(null);
    try {
      const next = await review(ids);
      if (!next) return;
      listPlace.current = listed();
      // Answers belong to the review they came from.
      setEntries([]);
      setNames(new Map(selection.lines.map((line) => [line.id, line.speaker])));
      setScope(next);
      setTicket(next.ticket);
      setStuck(false);
      setMarked(null);
      setFocusOn({ on: 'question' });
      settle();
    } catch (error) {
      const text = qa.saysIfSent(error, true);
      if (text.startsWith(qa.LINES_CHANGED)) setSelection(NONE);
      setProblem({ text });
      setFocusOn({ on: 'problem' });
    } finally {
      if (mine === turn.current) setReviewing(false);
    }
  }

  // Every Send uses its ticket up, and Stop, an edit or another review can
  // end one. Review the same lines again as soon as Rust can: it sends
  // nothing, and different lines are never swapped in.
  const lines = scope?.lines;
  const waitingForOther = anyOut && !busy;
  useEffect(() => {
    if (!lines || ticket || busy || anyOut || stuck) return;
    const mine = turn.current;
    void review(lines.map((line) => line.id)).then(
      (next) => {
        if (!next) return;
        if (sameLines(next.lines, lines)) {
          setScope(next);
          setTicket(next.ticket);
          return;
        }
        void cancelHeld().catch(() => {});
        setStuck(true);
        setProblem({
          text: `${qa.LINES_CHANGED}. Nothing more was sent. Select the lines again.`,
          lines: 'changed',
        });
      },
      (error: unknown) => {
        if (mine !== turn.current) return;
        const text = qa.saysIfSent(error, true);
        setStuck(true);
        const changed = text.startsWith(qa.LINES_CHANGED);
        setProblem((before) => ({
          text: !before
            ? // A question before this one may have gone out.
              text.replace('Nothing was sent.', 'Nothing more was sent.')
            : before.text === text
              ? text
              : `${before.text} ${changed ? 'Select the lines again.' : text.replace(' Nothing was sent.', '')}`,
          lines: changed ? 'changed' : undefined,
        }));
      },
    );
    // The last two drop a review that is out, so another has to start.
  }, [lines, ticket, busy, anyOut, stuck, sourceKey, ended]);

  // The other question ended, so the lines can be reviewed now.
  useLayoutEffect(() => {
    if (anyOut || scope || !problem?.text.startsWith(qa.IN_PROGRESS)) return;
    if (problemBox.current === document.activeElement)
      root.current?.querySelector<HTMLElement>('[role="listbox"]')?.focus();
    setProblem(null);
  }, [anyOut]);

  // Another revision of the saved meeting, or the end of the call: the old
  // ticket is no good, but the same lines may be.
  const before = useRef({ sourceKey, ended });
  useLayoutEffect(() => {
    const was = before.current;
    before.current = { sourceKey, ended };
    if (was.sourceKey === sourceKey && was.ended === ended) return;
    if (busy) {
      if (was.ended === ended) return;
      stopWaiting(
        'Meeting ended. Stopped waiting. A question already sent may still be billed.',
      );
      void cancelHeld().catch(() => {});
      return;
    }
    turn.current++;
    setReviewing(false);
    if (!scope) return;
    void cancelHeld().catch(() => {});
    setTicket(null);
    if (stuck) {
      // Its refusal goes. What became of an earlier question stays.
      if (focused(problemBox.current) && !earlier?.failed)
        setFocusOn({ on: 'question' });
      setProblem(null);
    }
    setStuck(false);
  }, [sourceKey, ended]);

  function stopWaiting(why: string) {
    if (focused(cancelButton.current)) setFocusOn({ on: 'question' });
    turn.current++;
    sending.current = false;
    setBusy(false);
    setEarlier({ text: why });
  }
  async function send() {
    const asked = question.trim();
    if (
      !ticket ||
      !scope ||
      !asked ||
      sending.current ||
      waitingForOther ||
      performance.now() - lastSend.current < SEND_AGAIN_MS
    )
      return;
    const mine = turn.current;
    sending.current = true;
    lastSend.current = performance.now();
    input.current?.focus();
    setTicket(null);
    setBusy(true);
    setProblem(null);
    const kept = earlier;
    setEarlier(null);
    setSaid('');
    try {
      const answer = await qa.askSelectedLines(source, ticket, asked);
      if (mine !== turn.current) return;
      setEntries((old) => [...old, { key: ticket, question: asked, answer }]);
      setQuestion('');
      setSaid('Answer ready. Check it against the lines.');
      if (focused(cancelButton.current)) setFocusOn({ on: 'question' });
    } catch (error) {
      if (mine !== turn.current) return;
      const text = qa.saysIfSent(error);
      // This one never left, so the earlier warning still holds.
      if (!qa.mayBeBilled(text)) setEarlier(kept);
      if (text.startsWith(qa.SELECTION_EXPIRED))
        setProblem({
          text: 'This review had expired. Nothing was sent. The same lines are being checked again. Press Send when it is ready.',
        });
      else if (qa.mayBeBilled(text)) setEarlier({ text, failed: true });
      else setProblem({ text });
      if (focused(input.current, cancelButton.current))
        setFocusOn({ on: 'problem' });
    } finally {
      if (mine === turn.current) {
        lastSend.current = performance.now();
        held.current = null;
        sending.current = false;
        setBusy(false);
      }
    }
  }
  async function cancel() {
    if (!sending.current) return;
    setFocusOn({ on: 'question' });
    stopWaiting(
      'Stopped waiting. A question already sent may still be billed.',
    );
    const mine = turn.current;
    try {
      await cancelHeld();
    } catch (error) {
      if (mine === turn.current) setProblem({ text: String(error) });
    }
  }
  function close(event: UIEvent) {
    dropSecondPress(event.nativeEvent);
    onClose({
      place: scope ? listPlace.current : listed(),
      line: scope?.lines[0].id,
    });
  }
  function backToList(event: MouseEvent, keep: boolean) {
    dropSecondPress(event.nativeEvent);
    turn.current++;
    void cancelHeld().catch(() => {});
    setTicket(null);
    setScope(null);
    setProblem(null);
    setSaid('');
    if (!keep) setSelection(NONE);
  }
  function showSource(event: MouseEvent, line: qa.QaLine) {
    dropSecondPress(event.nativeEvent);
    setMarked(line.id);
    setSaid(`Line ${clockTime(line.atMs)}: ${line.text}`);
    linesBox.current
      ?.querySelector(`[data-line="${CSS.escape(line.id)}"]`)
      ?.scrollIntoView({ block: 'nearest' });
  }

  // The list may have been far down the transcript. Start at the question.
  const asking = !!scope;
  useLayoutEffect(() => {
    if (!asking) return;
    const box = scroller();
    if (box) box.scrollTop = 0;
    const section = root.current!;
    const { top } = section.getBoundingClientRect();
    if (top < 0 || top > window.innerHeight / 2)
      section.scrollIntoView({ block: 'start' });
  }, [asking]);

  // Bring a new answer into view, unless the person has gone elsewhere.
  useLayoutEffect(() => {
    if (entries.length && root.current?.contains(document.activeElement))
      root.current
        .querySelector('.selected-lines-answer:last-of-type')
        ?.scrollIntoView({ block: 'nearest' });
  }, [entries]);

  const failed = !!scope && earlier?.failed;
  const notice = earlier && !earlier.failed ? earlier.text : '';
  const problemView = (problem || failed) && (
    <div ref={problemBox} tabIndex={-1} role="alert" className="ask-error">
      {failed && <p>{earlier.text}</p>}
      {problem && <p>{problem.text}</p>}
      {scope && stuck && problem && (
        <div className="ask-actions">
          {problem.lines ? (
            <button
              type="button"
              className="secondary-button"
              onClick={(event) => backToList(event, false)}
            >
              Select lines again
            </button>
          ) : (
            // An edited or deleted meeting has to be opened again.
            !problem.text.includes(qa.MEETING_CHANGED) && (
              <button
                type="button"
                className="secondary-button"
                onClick={(event) => {
                  dropSecondPress(event.nativeEvent);
                  setProblem(null);
                  setStuck(false);
                  setFocusOn({ on: 'question' });
                }}
              >
                Try again
              </button>
            )
          )}
        </div>
      )}
    </div>
  );
  const count = scope?.lines.length ?? 0;
  /** The saved meeting was edited or deleted: nothing more can be sent. */
  const gone = stuck && !!problem?.text.includes(qa.MEETING_CHANGED);
  return (
    <section
      ref={root}
      className="meeting-ask selected-lines"
      // WebKit doesn't focus a clicked button. Focus stays in here instead, so
      // Escape still works.
      tabIndex={-1}
      aria-label="Ask about selected lines"
      onKeyDown={(event) => {
        if (event.key !== 'Escape' || event.nativeEvent.isComposing) return;
        event.preventDefault();
        event.stopPropagation();
        close(event);
      }}
    >
      {!scope ? (
        <SelectLines
          rows={rows}
          rowElement={rowElement}
          place={listPlace.current}
          selection={selection}
          onSelect={(next) => {
            setSelection(next);
            setProblem(null);
          }}
          reviewing={reviewing}
          problem={
            <>
              {earlier && (
                <p className="ask-notice">Your last question: {earlier.text}</p>
              )}
              {problemView}
            </>
          }
          onReview={(event) => {
            dropSecondPress(event.nativeEvent);
            void reviewSelection();
          }}
          onCancel={close}
        />
      ) : (
        <>
          <div className="select-lines-head">
            <h2 tabIndex={-1}>
              Ask about {lineCount(count)}, {timeRange(scope.lines)}
            </h2>
            <button type="button" className="text-button" onClick={close}>
              Back to transcript
            </button>
          </div>
          {!problem?.lines && (
            <>
              <ol
                ref={linesBox}
                className="selected-lines-box"
                aria-label="Lines that will be sent"
                tabIndex={0}
              >
                {scope.lines.map((line, index) => {
                  const name = names.get(line.id) ?? '';
                  const before = scope.lines[index - 1];
                  return (
                    <li
                      key={line.id}
                      data-line={line.id}
                      className={marked === line.id ? 'is-marked' : undefined}
                    >
                      <time>{clockTime(line.atMs)}</time>
                      <span className="select-line-words">
                        {name && name !== (before && names.get(before.id)) && (
                          <span className="select-line-speaker">{name}</span>
                        )}
                        <span>{line.text}</span>
                      </span>
                    </li>
                  );
                })}
              </ol>
              {!gone && (
                <button
                  type="button"
                  className="text-button selected-lines-change"
                  disabled={busy}
                  onClick={(event) => backToList(event, true)}
                >
                  Change lines
                </button>
              )}
            </>
          )}
          {entries.map((entry) => (
            <article className="selected-lines-answer" key={entry.key}>
              <h3>{entry.question}</h3>
              <AskAnswerBody text={entry.answer.answer} />
              {entry.answer.checks?.map((check) => (
                <p className="ask-check" key={check}>
                  {check}
                </p>
              ))}
              <div className="ask-citations">
                {!problem?.lines &&
                  entry.answer.citations.map((cited) => {
                    const line = scope.lines.find(({ id }) => id === cited);
                    return (
                      line && (
                        <button
                          type="button"
                          className="text-button"
                          key={cited}
                          aria-pressed={marked === cited}
                          onClick={(event) => showSource(event, line)}
                        >
                          Line {clockTime(line.atMs)}
                        </button>
                      )
                    );
                  })}
                <span className="muted">
                  {entry.answer.insufficient
                    ? 'Model answer · not in the selected lines'
                    : 'Model answer. It can be wrong.'}
                </span>
              </div>
            </article>
          ))}
          {problemView}
          <form
            onSubmit={(event) => {
              event.preventDefault();
              void send();
            }}
          >
            <label htmlFor={`${id}-question`} className="visually-hidden">
              Your question about these lines
            </label>
            <textarea
              ref={input}
              id={`${id}-question`}
              value={question}
              maxLength={2000}
              rows={2}
              readOnly={busy}
              placeholder={
                entries.length
                  ? 'Ask another question about these lines'
                  : 'Ask about these lines'
              }
              aria-describedby={`${id}-scope`}
              onChange={(event) =>
                setQuestion(
                  Array.from(event.target.value).slice(0, 1000).join(''),
                )
              }
              onKeyDown={(event) => {
                if (event.key !== 'Enter' || event.nativeEvent.isComposing)
                  return;
                // Enter held from the list must not type into the question.
                if (event.repeat) event.preventDefault();
                else if (event.metaKey || event.ctrlKey) {
                  event.preventDefault();
                  void send();
                }
              }}
            />
            <div className="ask-actions">
              <button
                className="primary-button"
                type="submit"
                disabled={
                  !ticket || busy || waitingForOther || !question.trim()
                }
                aria-describedby={`${id}-scope`}
                onKeyDown={(event) => {
                  if (event.key === 'Enter' && event.repeat)
                    event.preventDefault();
                }}
              >
                {busy ? 'Answering…' : 'Send'}
              </button>
              {busy && (
                <button
                  ref={cancelButton}
                  type="button"
                  className="secondary-button"
                  onClick={() => void cancel()}
                >
                  Cancel answer
                </button>
              )}
              {problemView && question ? (
                <span className="muted">Your question is kept.</span>
              ) : null}
              {question.length > 0 && (
                <span className="muted ask-char-count">
                  {Array.from(question).length}/1,000
                </span>
              )}
            </div>
            <p
              role="status"
              className={
                busy || waitingForOther || notice
                  ? 'ask-notice'
                  : 'visually-hidden'
              }
            >
              {busy
                ? 'Waiting for a model answer. You can cancel.'
                : waitingForOther
                  ? `${notice ? `${notice} ` : ''}An earlier question is still in progress. You can send when it ends, within about 30 seconds.`
                  : notice || said}
            </p>
            {!problem?.lines && !gone && (
              <p className="ask-scope" id={`${id}-scope`}>
                Sends only {count === 1 ? 'this line' : `these ${count} lines`},
                with {count === 1 ? 'its time' : 'their times'}, and your
                question to {scope.providerName} · {scope.model}. No speaker
                names. At most ${dollars(scope.worstMicroUsd)} (estimate). Uses
                one of Ask’s 20 sends.
                {entries.length > 0 &&
                  ' Each question stands alone: earlier answers aren’t sent.'}
              </p>
            )}
          </form>
        </>
      )}
    </section>
  );
}
