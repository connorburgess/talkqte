import { useEffect, useId, useMemo, useRef, useState } from 'react';
import {
  cancelMeetingNotes,
  discardMeetingNotes,
  dollars,
  keepMeetingNotes,
  likelyDollars,
  meetingNotesPlan,
  meetingNotesResult,
  mostDollars,
  notesCostLine,
  planChanged,
  writeMeetingNotes,
  type CheckItem,
  type MeetingNotesPlan,
  type MeetingNotesResult,
} from '../lib/meetingNotes';
import { dropHeldPresses } from '../lib/secondPress';
import type { Snapshot } from '../lib/types';
import { NotesModelNotice } from './NotesModelNotice';
import { ActionFollowUp, type FollowUp } from './ActionFollowUp';
import './meeting-notes.css';

/** How long a key pressed twice counts as one press. */
const SETTLE_MS = 500;

const sectionNames: Record<CheckItem['section'], string> = {
  summary: 'Summary',
  decisions: 'Decision',
  actions: 'Action item',
  openQuestions: 'Open question',
};

function message(error: unknown, fallback: string) {
  if (error instanceof Error && error.message) return error.message;
  if (typeof error === 'string' && error) return error;
  return fallback;
}

/** What the next press would send: only a read plan can be sent. */
type FirstPlan =
  | { state: 'reading' }
  | { state: 'ready'; round: number; plan: MeetingNotesPlan }
  | { state: 'unread'; round: number; why: string };

/** After a live session with a transcript has ended: the person may generate
 * meeting notes in one click using their configured cue & notes provider key,
 * with the model and its estimated cost already on screen.
 * Checked notes are editable and join the export when kept. */
export function MeetingNotes({
  snapshot,
  openPlanTrigger = 0,
  followUp,
  onCitation,
}: {
  snapshot: Snapshot;
  openPlanTrigger?: number;
  followUp: FollowUp;
  onCitation: (line: string, origin: HTMLButtonElement) => void;
}) {
  const id = useId();
  const [pending, setPending] = useState<'keep' | 'discard' | null>(null);
  useEffect(
    () => setPending(null),
    [followUp.draft.preview, followUp.draft.dirty, snapshot.session],
  );
  const phase = followUp.draft.deleted
    ? 'deleted'
    : (snapshot.meetingNotes ?? 'none');
  const ended =
    snapshot.live &&
    snapshot.status === 'ended' &&
    snapshot.transcript.length > 0;
  const [includeNotes, setIncludeNotes] = useState(false);
  const [busy, setBusy] = useState(false);
  const [error, setError] = useState('');
  const [copyStatus, setCopyStatus] = useState('');
  const [result, setResult] = useState<MeetingNotesResult | null>(null);
  const [text, setText] = useState('');
  const [retryPlan, setRetryPlan] = useState<MeetingNotesPlan | null>(null);
  const reviewHeading = useRef<HTMLHeadingElement>(null);
  const reviewButton = useRef<HTMLButtonElement>(null);
  const activeSession = useRef(snapshot.session);
  activeSession.current = snapshot.session;
  const mounted = useRef(true);
  useEffect(() => {
    mounted.current = true;
    return () => {
      mounted.current = false;
    };
  }, []);
  const current = (sessionId: string) =>
    mounted.current && activeSession.current === sessionId;
  const sectionRef = useRef<HTMLElement>(null);
  const resultHeading = useRef<HTMLHeadingElement>(null);
  const failureMessage = useRef<HTMLDivElement>(null);
  const writeButton = useRef<HTMLButtonElement>(null);
  const session = useRef(phase);
  const handledTrigger = useRef(0);
  // Move focus to the checked notes once they are on screen.
  const focusResult = useRef(false);

  // A new session (phase back to none) clears whatever was on screen.
  useEffect(() => {
    if (
      phase === 'deleted' ||
      (phase === 'none' && session.current !== 'none')
    ) {
      setResult(null);
      setText('');
      setError('');
      setCopyStatus('');
      setIncludeNotes(false);
    }
    session.current = phase;
  }, [phase]);

  useEffect(() => {
    setRetryPlan(null);
    setBusy(false);
    setError('');
    setCopyStatus('');
    setResult(null);
    setText('');
    setIncludeNotes(false);
  }, [snapshot.session]);

  // Editing the scope invalidates an unsent review. Rust also checks its digest.
  useEffect(() => {
    setRetryPlan(null);
  }, [includeNotes, snapshot.notes, phase]);

  useEffect(() => {
    if (retryPlan) reviewHeading.current?.focus();
  }, [retryPlan]);

  // Draft, failure and kept notes live in Rust; read them when shown.
  useEffect(() => {
    if (phase !== 'draft' && phase !== 'failed' && phase !== 'kept') return;
    let live = true;
    meetingNotesResult().then(
      (next) => {
        if (!live) return;
        setResult(next);
        if (next.draft) setText(next.draft.markdown);
        else if (next.kept) setText(next.kept);
      },
      () => {},
    );
    return () => {
      live = false;
    };
  }, [phase, snapshot.session]);

  // The model and cost beside Generate notes, read again whenever what would
  // be sent changes. Rust sends only what the line on screen describes.
  const [first, setFirst] = useState<FirstPlan>({ state: 'reading' });
  const [reading, setReading] = useState(0);
  const offered = phase === 'none' && ended;
  const input = useMemo(
    () =>
      offered
        ? JSON.stringify([
            snapshot.transcript,
            snapshot.speakerNames,
            snapshot.speakerMerges,
          ])
        : '',
    [
      offered,
      snapshot.transcript,
      snapshot.speakerNames,
      snapshot.speakerMerges,
    ],
  );
  const sentNotes = includeNotes ? snapshot.notes : null;
  useEffect(() => {
    if (!offered) return;
    let live = true;
    setFirst({ state: 'reading' });
    // A short wait, so typing in the included notes asks once.
    const timer = setTimeout(
      () =>
        meetingNotesPlan(sentNotes !== null).then(
          (plan) => live && setFirst({ state: 'ready', round: reading, plan }),
          (failure) =>
            live &&
            setFirst({
              state: 'unread',
              round: reading,
              why: message(failure, 'Nothing was sent.'),
            }),
        ),
      sentNotes === null ? 0 : 200,
    );
    return () => {
      live = false;
      clearTimeout(timer);
    };
  }, [offered, input, sentNotes, snapshot.session, reading]);
  const isReading = first.state === 'reading' || first.round !== reading;
  const plan = !isReading && first.state === 'ready' ? first.plan : null;
  const notice = plan?.modelNotice;

  // Focus waits until the plan is read: the button is disabled before that.
  const focusOffer = useRef(false);
  const keepButton = useRef<HTMLButtonElement>(null);
  useEffect(() => {
    if (!focusOffer.current || busy || phase === 'writing') return;
    if (offered && isReading) return;
    focusOffer.current = false;
    keysQuietUntil.current = performance.now() + SETTLE_MS;
    (notice ? keepButton : writeButton).current?.focus();
  }, [isReading, notice, offered, busy, phase]);

  // Keep hands its focus to Generate notes, which sends and is billed. For
  // this long after that, a key does nothing there.
  const keysQuietUntil = useRef(0);

  const readAgain = () => {
    focusOffer.current = true;
    setReading((n) => n + 1);
  };

  // Triggered when the person clicks Write notes from the floating dock.
  useEffect(() => {
    if (!openPlanTrigger || openPlanTrigger <= handledTrigger.current) return;
    if (!ended) return;
    handledTrigger.current = openPlanTrigger;
    sectionRef.current?.scrollIntoView({ block: 'center' });
    if (phase === 'none') {
      readAgain();
    } else if (phase === 'draft') {
      resultHeading.current?.focus();
    }
  }, [openPlanTrigger, ended, phase]);

  useEffect(() => {
    if (focusResult.current && resultHeading.current) {
      focusResult.current = false;
      resultHeading.current.focus();
    }
  });

  // The pressed button goes with its step. Focus stays in this section, so
  // that Tab goes on from here.
  const pressed = useRef(false);
  useEffect(() => {
    if (!pressed.current) return;
    pressed.current = false;
    if (document.activeElement === document.body)
      sectionRef.current?.focus({ preventScroll: true });
  }, [phase]);

  const generate = async () => {
    // Without a plan on screen a press only reads it again.
    if (!plan) return readAgain();
    if (notice) return;
    pressed.current = true;
    setBusy(true);
    setError('');
    const sessionId = snapshot.session;
    try {
      const draft = await writeMeetingNotes(includeNotes, plan.fingerprint);
      if (!current(sessionId)) return;
      setResult({ draft, spentMicroUsd: draft.spentMicroUsd });
      setText(draft.markdown);
      focusResult.current = true;
    } catch (failure) {
      if (!current(sessionId)) return;
      const why = message(failure, 'No notes were written.');
      setError(
        why.startsWith(planChanged)
          ? 'The model, its price or the meeting changed since the line below Generate notes was shown. Nothing was sent. Check the new line, then press Generate notes again.'
          : why,
      );
      // While notes can still be generated, show what a new press would send.
      readAgain();
      requestAnimationFrame(() => {
        if (!writeButton.current) failureMessage.current?.focus();
      });
    } finally {
      if (current(sessionId)) setBusy(false);
    }
  };

  const reviewRetry = async () => {
    const sessionId = snapshot.session;
    setBusy(true);
    setError('');
    try {
      const plan = await meetingNotesPlan(includeNotes, true);
      if (current(sessionId)) setRetryPlan(plan);
    } catch (failure) {
      if (current(sessionId))
        setError(
          message(
            failure,
            'The retry could not be reviewed. Nothing was sent.',
          ),
        );
    } finally {
      if (current(sessionId)) setBusy(false);
    }
  };

  const confirmRetry = async () => {
    if (!retryPlan || busy) return;
    const sessionId = snapshot.session;
    const plan = retryPlan;
    setRetryPlan(null);
    setBusy(true);
    setError('');
    try {
      // A changed plan always returns to review; never replan and send a retry.
      const draft = await writeMeetingNotes(
        includeNotes,
        plan.fingerprint,
        true,
      );
      if (!current(sessionId)) return;
      setResult({ draft, spentMicroUsd: draft.spentMicroUsd });
      setText(draft.markdown);
      focusResult.current = true;
    } catch (failure) {
      if (!current(sessionId)) return;
      setError(message(failure, 'No notes were written.'));
      const next = await meetingNotesResult().catch(() => null);
      if (!current(sessionId)) return;
      setResult(next);
      requestAnimationFrame(() =>
        (
          reviewButton.current ??
          failureMessage.current ??
          sectionRef.current
        )?.focus(),
      );
    } finally {
      if (current(sessionId)) setBusy(false);
    }
  };

  const act = async (work: () => Promise<void>, fallback: string) => {
    pressed.current = true;
    setBusy(true);
    setError('');
    setCopyStatus('');
    try {
      await work();
    } catch (failure) {
      pressed.current = false;
      setError(message(failure, fallback));
      requestAnimationFrame(() => failureMessage.current?.focus());
    } finally {
      setBusy(false);
    }
  };

  const copyContent = async (content: string, label: string) => {
    try {
      await navigator.clipboard.writeText(content);
      setCopyStatus(`${label} copied to clipboard.`);
    } catch {
      setCopyStatus(
        'Clipboard unavailable. Select and copy the text directly.',
      );
    }
  };

  const providerConsole = (providerName?: string) => {
    switch (providerName) {
      case 'OpenAI':
        return 'OpenAI Platform';
      case 'Gemini':
        return 'Google AI Studio';
      default:
        return 'Anthropic Console';
    }
  };
  if (!ended && phase === 'none') return null;
  const resultProvider = result?.providerName ?? result?.draft?.providerName;
  const resultCustom = result?.customModel ?? result?.draft?.customModel;
  const cost =
    result?.spentMicroUsd !== undefined && result?.spentMicroUsd !== null
      ? ` Latest request estimated cost: ${result.spentMicroUsd < 5_000 ? '' : 'about '}${likelyDollars(result.spentMicroUsd)}.`
      : resultCustom
        ? ` Estimated cost unavailable for custom model; check ${providerConsole(resultProvider)}.`
        : '';

  const chip =
    phase === 'writing'
      ? { label: 'Generating…', tone: 'is-checking' }
      : phase === 'draft'
        ? { label: 'Editable draft', tone: 'is-set' }
        : phase === 'kept'
          ? { label: 'Kept', tone: 'is-set' }
          : phase === 'failed'
            ? { label: 'Failed', tone: 'is-failed' }
            : phase === 'discarded'
              ? { label: 'Discarded', tone: '' }
              : null;

  // Every button here is a secondary one: the page's one main button opens or
  // saves the meeting that just ended.
  return (
    <section
      ref={sectionRef}
      className={`meeting-notes${phase === 'none' ? ' is-prompt' : ''}`}
      onKeyDown={dropHeldPresses}
      tabIndex={-1}
      aria-labelledby={`${id}-title`}
    >
      <div className="meeting-notes-head">
        <h2 id={`${id}-title`}>Meeting notes</h2>
        {chip && (
          <span
            className={`meeting-notes-chip${chip.tone ? ` ${chip.tone}` : ''}`}
            aria-hidden="true"
          >
            {chip.label}
          </span>
        )}
      </div>

      {phase === 'none' && (
        <>
          <p className="meeting-notes-help">
            Generate a cited summary, decisions, action items, and open
            questions.
          </p>
          <div className="meeting-notes-controls">
            <button
              ref={writeButton}
              className="secondary-button"
              disabled={busy || isReading || !!notice}
              aria-describedby={`${id}-cost${notice ? ` ${id}-retired` : ''}`}
              onClick={(event) => {
                // A key press reports no click count.
                if (!event.detail && performance.now() < keysQuietUntil.current)
                  return;
                void generate();
              }}
            >
              Generate notes
            </button>
            <div className="meeting-notes-choice">
              <input
                id={`${id}-include`}
                type="checkbox"
                checked={includeNotes}
                disabled={busy}
                onChange={(event) => setIncludeNotes(event.target.checked)}
              />
              <label htmlFor={`${id}-include`}>Include my notes</label>
            </div>
            <p id={`${id}-cost`} className="meeting-notes-cost" role="status">
              {isReading
                ? 'Reading the model and cost…'
                : first.state === 'ready'
                  ? notesCostLine(first.plan)
                  : `The model and cost could not be read, so nothing can be sent yet. ${first.why}`}
            </p>
          </div>
          {plan && notice && (
            <NotesModelNotice
              id={`${id}-retired`}
              notice={notice}
              model={plan.model}
              disabled={busy}
              buttonRef={keepButton}
              onKept={readAgain}
            />
          )}
        </>
      )}

      {phase === 'writing' && (
        <div className="meeting-notes-writing">
          <p role="status">
            Writing meeting notes… This can take a minute or two.
          </p>
          <button
            className="secondary-button"
            onClick={() => void cancelMeetingNotes()}
          >
            Stop waiting
          </button>
        </div>
      )}

      {phase === 'draft' && result?.draft && (
        <div className="meeting-notes-result">
          <h3 ref={resultHeading} tabIndex={-1}>
            Check, edit, then keep or discard
          </h3>
          <p role="status">Model-written — verify against cited lines.{cost}</p>
          {result.draft.notice && (
            <p className="meeting-notes-help meeting-notes-notice">
              {result.draft.notice}
            </p>
          )}
          <label htmlFor={`${id}-text`}>Notes to keep, editable</label>
          <textarea
            id={`${id}-text`}
            value={text}
            disabled={busy}
            spellCheck
            onChange={(event) => setText(event.target.value)}
          />
          <details className="meeting-notes-sources">
            <summary>Where each item came from</summary>
            <ul>
              {result.draft.items.map((item, index) => (
                <li key={index}>
                  <p>
                    <strong>{sectionNames[item.section]}:</strong> {item.text}
                    {item.shortened && ' (shortened)'}
                  </p>
                  <ul>
                    {item.sources.map((source) => (
                      <li key={source.label}>
                        <span className="meeting-notes-at">{source.label}</span>{' '}
                        “{source.text}”
                      </li>
                    ))}
                  </ul>
                </li>
              ))}
            </ul>
          </details>
          {!followUp.draft.deleted && (
            <ActionFollowUp
              key={snapshot.session}
              items={result.draft.items}
              busy={busy}
              followUp={followUp}
              transcript={snapshot.transcript}
              onCitation={onCitation}
            />
          )}
          {pending && (
            <p className="meeting-notes-error" role="alert">
              Your edited follow-up may be lost. Copy it before you {pending}{' '}
              the notes, or continue without copying.
            </p>
          )}
          <div className="meeting-notes-actions">
            <button
              className="secondary-button"
              disabled={busy || !text.trim()}
              onClick={() => {
                if (followUp.draft.dirty && pending !== 'keep')
                  return setPending('keep');
                setPending(null);
                void act(
                  () => keepMeetingNotes(text),
                  'The notes could not be kept.',
                );
              }}
            >
              {pending === 'keep'
                ? 'Keep and clear follow-up'
                : 'Keep with this meeting'}
            </button>
            <button
              className="secondary-button meeting-notes-danger"
              disabled={busy}
              onClick={() => {
                if (followUp.draft.dirty && pending !== 'discard')
                  return setPending('discard');
                setPending(null);
                void act(
                  discardMeetingNotes,
                  'The notes could not be discarded.',
                );
              }}
            >
              {pending === 'discard'
                ? 'Discard notes and follow-up'
                : 'Discard'}
            </button>
            {pending && (
              <button
                className="secondary-button"
                onClick={() => setPending(null)}
              >
                Cancel
              </button>
            )}
          </div>
        </div>
      )}

      {phase === 'kept' && (
        <div className="meeting-notes-result">
          <p role="status">
            Notes kept. Included when you export, after your own notes.
          </p>
          <pre>{result?.kept ?? text}</pre>
          <div className="meeting-notes-actions">
            <button
              type="button"
              className="secondary-button"
              disabled={busy}
              onClick={() => void copyContent(result?.kept ?? text, 'Notes')}
            >
              Copy notes
            </button>
            <button
              className="secondary-button meeting-notes-danger"
              disabled={busy}
              onClick={() =>
                void act(discardMeetingNotes, 'The notes could not be removed.')
              }
            >
              Remove kept notes
            </button>
          </div>
          {copyStatus && (
            <p className="meeting-notes-help" role="status">
              {copyStatus}
            </p>
          )}
        </div>
      )}

      {phase === 'failed' && (
        <>
          {result?.failure && !error && (
            <div
              ref={failureMessage}
              tabIndex={-1}
              role="alert"
              className="meeting-notes-error"
            >
              <p>{result.failure}</p>
            </div>
          )}
          {result?.retryAvailable && !retryPlan && (
            <>
              <p className="meeting-notes-help">
                Your transcript is kept. You can review one retry: it sends the
                transcript again, which can cost another charge (shown before
                you send).
              </p>
              <div className="meeting-notes-choice">
                <input
                  id={`${id}-retry-notes`}
                  type="checkbox"
                  checked={includeNotes}
                  disabled={busy}
                  onChange={(event) => setIncludeNotes(event.target.checked)}
                />
                <label htmlFor={`${id}-retry-notes`}>
                  Include my notes in retry
                </label>
              </div>
              <div className="meeting-notes-actions">
                <button
                  ref={reviewButton}
                  className="secondary-button"
                  disabled={busy}
                  onClick={() => void reviewRetry()}
                >
                  Review one retry
                </button>
              </div>
            </>
          )}
          {!result?.retryAvailable && result && (
            <p className="meeting-notes-help">
              No retry is available for this result. The transcript remains
              available to review and export.
            </p>
          )}
          {retryPlan && (
            <div
              className="meeting-notes-retry"
              aria-labelledby={`${id}-retry-title`}
              onKeyDown={(event) => {
                if (event.key === 'Escape' && !busy) {
                  event.preventDefault();
                  setRetryPlan(null);
                  requestAnimationFrame(() => reviewButton.current?.focus());
                }
              }}
            >
              <h3 id={`${id}-retry-title`} ref={reviewHeading} tabIndex={-1}>
                Review the final retry
              </h3>
              <dl className="meeting-notes-review-meta">
                <div>
                  <dt>Destination</dt>
                  <dd>
                    {retryPlan.destination} · {retryPlan.model}
                  </dd>
                </div>
                <div>
                  <dt>Request</dt>
                  <dd>
                    {retryPlan.transcriptLines} transcript lines (
                    {retryPlan.kilobytes} kB),{' '}
                    {retryPlan.noteLines === undefined
                      ? 'without your notes'
                      : `with ${retryPlan.noteLines} lines of your notes`}
                  </dd>
                </div>
                <div>
                  <dt>This retry</dt>
                  <dd>
                    Likely {likelyDollars(retryPlan.likelyMicroUsd ?? 0)}, at
                    most {mostDollars(retryPlan.worstMicroUsd ?? 0)} estimated
                  </dd>
                </div>
                <div>
                  <dt>Combined cap</dt>
                  <dd>
                    Combined worst-case estimate:{' '}
                    {dollars(
                      (retryPlan.priorReservedMicroUsd ?? 0) +
                        (retryPlan.worstMicroUsd ?? 0),
                    )}{' '}
                    (prior reserved:{' '}
                    {dollars(retryPlan.priorReservedMicroUsd ?? 0)}; within the
                    $1.00 limit)
                  </dd>
                </div>
              </dl>
              <p className="meeting-notes-help">
                Speaker labels and assigned names are included. Imported prior
                context, cues and audio are excluded. Estimates are not a bill;
                prior usage remains reserved even when its reported cost is
                missing. The same citation checks apply. A failed retry is final
                for this meeting.
              </p>
              <div className="meeting-notes-actions">
                <button
                  className="secondary-button"
                  disabled={busy}
                  onClick={() => void confirmRetry()}
                >
                  Send final retry
                </button>
                <button
                  className="secondary-button"
                  disabled={busy}
                  onClick={() => {
                    setRetryPlan(null);
                    requestAnimationFrame(() => reviewButton.current?.focus());
                  }}
                >
                  Cancel review
                </button>
              </div>
            </div>
          )}
        </>
      )}

      {phase === 'deleted' && (
        <p role="status">
          The source meeting was deleted. No generated notes or follow-up
          remain.
        </p>
      )}
      {phase === 'discarded' && (
        <p className="meeting-notes-help" role="status">
          Notes discarded. A completed draft cannot be requested again.
        </p>
      )}

      {phase !== 'deleted' && error && (
        <div
          ref={failureMessage}
          tabIndex={-1}
          role="alert"
          className="meeting-notes-error"
        >
          <p>{error}</p>
          {phase === 'draft' && text.trim() && (
            <div className="meeting-notes-actions">
              <button
                type="button"
                className="secondary-button"
                onClick={() => void copyContent(text, 'Draft')}
              >
                Copy draft
              </button>
            </div>
          )}
          {copyStatus && phase === 'draft' && (
            <p className="meeting-notes-help" role="status">
              {copyStatus}
            </p>
          )}
        </div>
      )}
    </section>
  );
}
