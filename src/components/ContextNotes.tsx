import { useEffect, useId, useLayoutEffect, useRef, useState } from 'react';
import {
  ChevronDown,
  ChevronRight,
  FileText,
  History,
  Link2,
  X,
} from 'lucide-react';
import * as bridge from '../lib/bridge';
import { setKeptMeetingArchived } from '../lib/meetingHistory';
import {
  savedNotesExplanation,
  usePriorContextAvailability,
} from '../lib/priorContextAvailability';
import { PriorContextAvailability } from './PriorContextAvailability';
import type {
  ContextItem,
  GranolaStatus,
  NoteSummary,
  PickedNotes,
} from '../lib/types';
import {
  GranolaNoteFreshness,
  GranolaUpdateCheck,
  useGranolaUpdateCheck,
} from './GranolaUpdateCheck';
import { useSmoothHeight } from '../lib/useSmoothHeight';
import './context-date.css';

/**
 * A selected note's excerpt, held to a few lines so twenty notes stay
 * scannable beside the notebook. The whole imported excerpt is one click away.
 */
function ContextExcerpt({ text, title }: { text: string; title: string }) {
  const [open, setOpen] = useState(false);
  const [clamped, setClamped] = useState(false);
  const ref = useRef<HTMLParagraphElement>(null);
  const id = useId();
  useLayoutEffect(() => {
    const el = ref.current;
    if (!el || open || typeof ResizeObserver === 'undefined') return;
    const measure = () => setClamped(el.scrollHeight > el.clientHeight + 1);
    measure();
    const observer = new ResizeObserver(measure);
    observer.observe(el);
    return () => observer.disconnect();
  }, [open, text]);
  return (
    <>
      <p
        ref={ref}
        id={id}
        className={`context-item-excerpt${open ? '' : ' is-clamped'}`}
      >
        {text}
      </p>
      {(clamped || open) && (
        <button
          type="button"
          className="text-button context-excerpt-toggle"
          aria-expanded={open}
          aria-controls={id}
          aria-label={`${open ? 'Show less of' : 'Show all of'} ${title}`}
          onClick={() => setOpen((value) => !value)}
        >
          {open ? 'Show less' : 'Show all'}
        </button>
      )}
    </>
  );
}

/**
 * Prior notes the user imported from a file for this session. They are shown
 * apart from the conversation and excluded from Markdown exports. Sending them
 * to a cue provider requires a separate processing review and approval.
 */
export function ContextNotes({
  items,
  busy,
  onNotice,
  onGranola,
  onOpenMeetings,
  onOpenImportedContext,
  onOpenSettings,
}: {
  items: ContextItem[];
  busy: boolean;
  onNotice: (message: string) => void;
  /** Called whenever the Granola connection is known or changes. */
  onGranola?: (status: GranolaStatus) => void;
  onOpenMeetings?: () => void;
  onOpenImportedContext?: () => void;
  onOpenSettings?: () => void;
}) {
  const [expanded, setExpanded] = useState(false);
  const [infoOpen, setInfoOpen] = useState(false);
  const infoId = useId();
  const savedNotes = usePriorContextAvailability(
    expanded && items.length === 0,
  );
  const historyUnavailable =
    items.length === 0 &&
    savedNotes.state.phase === 'ready' &&
    savedNotes.state.listing.availability !== 'on';
  const emptyHistoryReason =
    items.length === 0 &&
    savedNotes.state.phase === 'ready' &&
    (savedNotes.state.listing.availability !== 'on' ||
      savedNotes.state.listing.meetings.length === 0 ||
      savedNotes.state.listing.meetings.every(
        (meeting) => 'hasNotes' in meeting && meeting.hasNotes === false,
      ))
      ? savedNotesExplanation(savedNotes.state)
      : null;
  const [picked, setPicked] = useState<PickedNotes | null>(null);
  const [pickedFrom, setPickedFrom] = useState<'file' | 'granola' | 'history'>(
    'file',
  );
  const [granola, setGranolaState] = useState<GranolaStatus>({
    connected: false,
    tools: [],
  });
  const granolaRevision = useRef(0);
  const updates = useGranolaUpdateCheck();
  const setGranola = (status: GranolaStatus) => {
    granolaRevision.current++;
    setGranolaState(status);
    updates.connectionChanged(status);
    onGranola?.(status);
  };
  // A finding belongs to the copy that was checked, not to a later one.
  useEffect(() => updates.keepOnly(items), [items]);
  const [signingIn, setSigningIn] = useState(false);
  const [listing, setListing] = useState(false);
  useEffect(() => {
    // A startup snapshot must not replace a later connection result or report
    // through a notebook view that has since closed.
    let active = true;
    const revision = granolaRevision.current;
    const receive = (status: GranolaStatus) => {
      if (active && revision === granolaRevision.current) setGranola(status);
    };
    bridge
      .granolaStatus()
      .then(receive)
      .catch(() => receive({ connected: false, tools: [] }));
    return () => {
      active = false;
    };
  }, []);
  const [chosen, setChosen] = useState<string[]>([]);
  // Dates the person entered for file notes that have none of their own.
  const [dates, setDates] = useState<Record<string, string>>({});
  const [filePathOpen, setFilePathOpen] = useState(false);
  const [filePath, setFilePath] = useState('');
  const [readingPath, setReadingPath] = useState(false);
  // Why that path could not be read, said beside it.
  const [pathProblem, setPathProblem] = useState('');
  const pathField = useRef<HTMLInputElement>(null);
  const pathProblemLine = useRef<HTMLParagraphElement>(null);
  const pathProblemId = useId();
  useEffect(() => {
    pathProblemLine.current?.scrollIntoView({ block: 'nearest' });
  }, [pathProblem]);
  const [working, setWorking] = useState(false);
  const [importing, setImporting] = useState(false);
  const [pickError, setPickError] = useState('');
  // Said beside the controls it is about: on a narrow window the top of the
  // page is out of sight from here.
  const [problem, setProblem] = useState('');
  const problemLine = useRef<HTMLParagraphElement>(null);
  useEffect(() => {
    problemLine.current?.scrollIntoView({ block: 'nearest' });
  }, [problem]);
  const operation = useRef(0);
  const granolaButton = useRef<HTMLButtonElement>(null);
  const historyButton = useRef<HTMLButtonElement>(null);
  const connectButton = useRef<HTMLButtonElement>(null);
  const cancelSignInButton = useRef<HTMLButtonElement>(null);
  const pathButton = useRef<HTMLButtonElement>(null);
  const returnConnectFocus = useRef(false);
  /** The pressed control, which cannot hold the focus while disabled. */
  const pressed = useRef<HTMLElement | null>(null);
  const dialog = useRef<HTMLDialogElement>(null);
  // Adding or removing a note eases the list's height instead of jumping.
  const listFrame = useRef<HTMLDivElement>(null);
  useSmoothHeight(
    listFrame,
    items.map((item) => `${item.provider}:${item.sourceId}`).join('\n'),
  );
  const selectionLimit =
    pickedFrom === 'granola' ? 10 : pickedFrom === 'file' ? 20 : 200;
  const allChosen =
    !!picked &&
    chosen.length === Math.min(picked.notes.length, selectionLimit) &&
    chosen.length > 0;
  // A file without a source date may stay undated; an entered date is optional.
  const needsDate = (note: NoteSummary) =>
    !!picked?.asksForDates && !note.sourceDate;
  const dateLabel = (note: NoteSummary) => {
    const duplicateTitle =
      !!note.fileName &&
      (picked?.notes.filter((other) => other.title === note.title).length ??
        0) > 1;
    return duplicateTitle
      ? `Date of ${note.title} (${note.fileName})`
      : `Date of ${note.title}`;
  };
  // A complete date the app accepts; a year before 1900 counts as missing.
  const entered = (id: string) => {
    const date = dates[id] ?? '';
    return /^\d{4}-\d{2}-\d{2}$/.test(date) && date >= '1900-01-01' ? date : '';
  };
  const invalidDates =
    picked?.notes.filter(
      (note) =>
        needsDate(note) &&
        chosen.includes(note.sourceId) &&
        !!dates[note.sourceId] &&
        !entered(note.sourceId),
    ).length ?? 0;
  const addButton = useRef<HTMLButtonElement>(null);
  const summary = useRef<HTMLElement>(null);
  const returnFocus = useRef(false);
  const returnAddAfterRemove = useRef(false);
  const focusBeforeRemoval = (button: HTMLButtonElement) => {
    // Removal disables the buttons and may unmount them. Move focus only
    // when it is on the activated control, before the asynchronous request.
    const wasFocused = document.activeElement === button;
    if (wasFocused) summary.current?.focus();
    return wasFocused;
  };
  useEffect(() => {
    if (picked) dialog.current?.showModal();
    else if (dialog.current?.open) dialog.current.close();
  }, [picked]);
  // Return to the control that opened this chooser after it is enabled again.
  useEffect(() => {
    if (!working && returnAddAfterRemove.current) {
      returnAddAfterRemove.current = false;
      if (document.activeElement === summary.current)
        addButton.current?.focus();
    }
    if (!picked && !working && returnFocus.current) {
      returnFocus.current = false;
      (pickedFrom === 'granola'
        ? granolaButton
        : pickedFrom === 'history'
          ? historyButton
          : addButton
      ).current?.focus();
    }
    if (!working && returnConnectFocus.current) {
      returnConnectFocus.current = false;
      connectButton.current?.focus();
    }
    // Nothing else took the focus: a file chooser was cancelled, or the
    // request failed.
    if (!working && pressed.current) {
      const control = pressed.current;
      pressed.current = null;
      if (document.activeElement === document.body) control.focus();
    }
  }, [picked, working, granola.connected]);
  // Connect Granola leaves while the browser has the sign-in, and Cancel
  // sign-in after it. The control in its place takes the focus.
  const followSignIn = useRef(false);
  useEffect(() => {
    if (!followSignIn.current) return;
    const left = document.activeElement === document.body;
    if (signingIn) {
      if (left) cancelSignInButton.current?.focus();
    } else if (!working) {
      followSignIn.current = false;
      if (left) (granolaButton.current ?? connectButton.current)?.focus();
    }
  }, [signingIn, working]);

  async function run(work: () => Promise<void>, opener?: HTMLElement | null) {
    const current = ++operation.current;
    const focused = document.activeElement;
    pressed.current =
      opener ??
      (focused instanceof HTMLButtonElement && focused.closest('.context-panel')
        ? focused
        : null);
    setWorking(true);
    setPickError('');
    setProblem('');
    setPathProblem('');
    try {
      await work();
    } catch (e) {
      if (current === operation.current) {
        const message = e instanceof Error ? e.message : String(e);
        if (picked) setPickError(message);
        else setProblem(message);
      }
    } finally {
      if (current === operation.current) {
        setWorking(false);
        setImporting(false);
      }
    }
  }
  const pick = () =>
    void run(async () => {
      const result = await bridge.pickContextFile();
      if (!result) return;
      returnFocus.current = true;
      setChosen([]);
      setDates({});
      setPickedFrom('file');
      setPicked(result);
    });
  const closePath = () => {
    setFilePath('');
    setPathProblem('');
    setFilePathOpen(false);
  };
  const readPath = () => {
    // Before the pressed button is disabled and lets the focus go.
    pathField.current?.focus();
    setReadingPath(true);
    void run(async () => {
      try {
        const result = await bridge.readContextFilePath(filePath);
        closePath();
        returnFocus.current = true;
        setChosen([]);
        setDates({});
        setPickedFrom('file');
        setPicked(result);
      } catch (e) {
        // The form stays open with the path in it, to be corrected.
        setPathProblem(e instanceof Error ? e.message : String(e));
      } finally {
        setReadingPath(false);
      }
    }, pathField.current);
  };
  const cancel = () =>
    void run(async () => {
      await bridge.command('cancel_context_import');
      setPicked(null);
    });
  // Sign-in opens the browser and waits for the return; Cancel sign-in
  // ends the wait. Nothing is read until the person lists and ticks notes.
  const connectGranola = () => {
    followSignIn.current = document.activeElement === connectButton.current;
    setSigningIn(true);
    void run(async () => {
      try {
        const status = await bridge.connectGranola();
        setGranola(status);
        onNotice(
          status.tools.includes('get_meetings')
            ? 'Granola connected. Choose which recent notes to bring in.'
            : 'Granola connected, but this account offers no note access.',
        );
      } finally {
        setSigningIn(false);
      }
    });
  };
  const cancelSignIn = () =>
    void bridge.command('cancel_granola_sign_in').catch(() => {});
  const chooseGranola = () =>
    void run(async () => {
      const current = operation.current;
      setListing(true);
      try {
        const result = await bridge.listGranolaNotes();
        if (current !== operation.current) return;
        returnFocus.current = true;
        setChosen([]);
        setPickedFrom('granola');
        setPicked(result);
      } finally {
        if (current === operation.current) setListing(false);
      }
    });
  const chooseHistory = () =>
    void run(async () => {
      const result = await bridge.listKeptMeetingsForContext();
      returnFocus.current = true;
      setChosen([]);
      setPickedFrom('history');
      setPicked(result);
    });
  const disconnectGranola = () =>
    void run(async () => {
      // Retire the listing UI immediately, independently of its response.
      // A failed disconnect keeps the connection and allows an explicit retry.
      setListing(false);
      setGranola(await bridge.disconnectGranola());
      returnConnectFocus.current = true;
      onNotice(
        'Granola disconnected. Imported notes stay until you remove them.',
      );
    });
  const importChosen = () =>
    void run(async () => {
      const current = operation.current;
      setImporting(true);
      const outcome = await bridge.importContextNotes(
        chosen,
        picked?.asksForDates
          ? Object.fromEntries(
              chosen.filter(entered).map((id) => [id, entered(id)]),
            )
          : undefined,
      );
      // Rust decides which earlier findings the import ended.
      if (pickedFrom === 'granola')
        void bridge
          .granolaStatus()
          .then((status) => updates.sync(status.freshness ?? []))
          .catch(() => {});
      if (current !== operation.current) return;
      setPicked(null);
      const parts = [
        outcome.added ? `${outcome.added} imported` : '',
        outcome.updated ? `${outcome.updated} updated` : '',
        outcome.shortened
          ? `${outcome.shortened} shortened to first 2,000 characters`
          : '',
        outcome.unchanged ? `${outcome.unchanged} already imported` : '',
        outcome.rejected
          ? `${outcome.rejected} skipped (invalid source or no text)`
          : '',
        outcome.overLimit ? `${outcome.overLimit} over the limit of 20` : '',
      ].filter(Boolean);
      onNotice(parts.length ? `${parts.join(', ')}.` : 'Nothing imported.');
    });

  return (
    <section className="context-panel" aria-label="Prior context">
      <details
        className="context-disclosure"
        onToggle={(event) => setExpanded(event.currentTarget.open)}
      >
        <summary
          ref={summary}
          onBlur={() => {
            returnAddAfterRemove.current = false;
          }}
          aria-disabled={working || undefined}
          onClick={(event) => {
            // Keep cancellation and disconnect reachable while a request is pending.
            if (working && event.currentTarget.closest('details')?.open)
              event.preventDefault();
          }}
        >
          <strong>Prior context</strong>
          <span className="muted small">
            {items.length === 1
              ? '1 note selected'
              : `${items.length} notes selected`}
            {granola.connected ? ' · Granola connected' : ''}
          </span>
        </summary>
        {items.length === 0 && (
          <PriorContextAvailability
            state={savedNotes.state}
            busy={busy || working}
            refresh={savedNotes.refresh}
            onOpenMeetings={onOpenMeetings}
            onOpenSettings={onOpenSettings}
          />
        )}
        <div className="context-heading">
          <div className="context-controls">
            <div className="context-actions">
              <button
                ref={addButton}
                className="secondary-button"
                disabled={busy || working}
                onClick={pick}
              >
                <FileText size={15} />
                Add notes from files
              </button>
              {bridge.desktop && (
                <button
                  ref={historyButton}
                  className="secondary-button"
                  disabled={busy || working || historyUnavailable}
                  onClick={chooseHistory}
                >
                  <History size={15} />
                  Choose saved meetings
                </button>
              )}
              {bridge.desktop &&
                (granola.connected ? (
                  <button
                    className="secondary-button"
                    disabled={busy || working}
                    ref={granolaButton}
                    onClick={chooseGranola}
                  >
                    <Link2 size={15} />
                    {listing
                      ? 'Loading Granola notes…'
                      : 'Choose Granola notes'}
                  </button>
                ) : !signingIn ? (
                  <button
                    ref={connectButton}
                    className="secondary-button"
                    disabled={busy || working}
                    onClick={connectGranola}
                  >
                    <Link2 size={15} />
                    Connect Granola
                  </button>
                ) : null)}
            </div>
            <div className="context-secondary-actions">
              <button
                ref={pathButton}
                className="text-button"
                disabled={busy || working}
                onClick={() => {
                  setFilePathOpen(true);
                  pathField.current?.focus();
                }}
              >
                Use a local file path
              </button>
              {onOpenImportedContext && (
                <button
                  type="button"
                  className="text-button"
                  disabled={busy || working}
                  onClick={onOpenImportedContext}
                >
                  Browse imported context
                </button>
              )}
              {bridge.desktop && granola.connected && (
                <button
                  className="text-button"
                  disabled={busy || (working && !listing)}
                  onClick={disconnectGranola}
                >
                  Disconnect Granola
                </button>
              )}
              {bridge.desktop && !granola.connected && signingIn && (
                <button
                  ref={cancelSignInButton}
                  className="text-button"
                  onClick={cancelSignIn}
                >
                  Cancel sign-in
                </button>
              )}
              {items.length > 0 && (
                <button
                  className="text-button"
                  disabled={busy || working}
                  onClick={(event) => {
                    returnAddAfterRemove.current = focusBeforeRemoval(
                      event.currentTarget,
                    );
                    void run(async () => {
                      const removed = await bridge.removeAllContext();
                      onNotice(
                        removed === 1
                          ? '1 imported note removed.'
                          : `${removed} imported notes removed.`,
                      );
                    });
                  }}
                >
                  Remove all
                </button>
              )}
            </div>
          </div>
        </div>
        {problem && (
          <p ref={problemLine} className="provider-keys-error" role="alert">
            {problem}
          </p>
        )}
        {filePathOpen && (
          <form
            className="context-path-form"
            onSubmit={(event) => {
              event.preventDefault();
              readPath();
            }}
          >
            <p className="muted small">
              If the system file chooser is unavailable, enter the full local
              path. This only lists notes for selection; nothing is imported
              yet.
            </p>
            <label>
              Local notes file path
              <input
                ref={pathField}
                value={filePath}
                readOnly={readingPath}
                aria-invalid={!!pathProblem || undefined}
                aria-describedby={pathProblem ? pathProblemId : undefined}
                autoFocus
                autoComplete="off"
                spellCheck={false}
                onChange={(event) => setFilePath(event.target.value)}
              />
            </label>
            {pathProblem && (
              <p
                ref={pathProblemLine}
                id={pathProblemId}
                className="provider-keys-error"
                role="alert"
              >
                {pathProblem}
              </p>
            )}
            <div className="context-actions">
              <button
                type="submit"
                className="secondary-button"
                disabled={busy || working || !filePath}
              >
                Read notes file
              </button>
              <button
                type="button"
                className="text-button"
                disabled={readingPath}
                onClick={() => {
                  closePath();
                  pathButton.current?.focus();
                }}
              >
                Cancel file path
              </button>
            </div>
          </form>
        )}
        {granola.connected && !granola.tools.includes('get_meetings') && (
          <p className="muted small connection-terms" role="status">
            Granola connected: no note access on this account.
          </p>
        )}
        {signingIn && (
          <p className="muted small" role="status">
            Sign in to Granola in your browser, then return here. Nothing is
            read until you choose notes.
          </p>
        )}
        {listing && (
          <p className="muted small" role="status">
            Loading recent notes… You can disconnect while you wait.
          </p>
        )}
        {granola.connected && granola.updateCheck && (
          <GranolaUpdateCheck
            updates={updates}
            count={items.filter((item) => item.provider === 'granola').length}
          />
        )}
        <div ref={listFrame} className="context-list-frame">
          {items.length > 0 && (
            <ul className="context-list">
              {items.map((item) => (
                <li key={`${item.provider}:${item.sourceId}`}>
                  <div>
                    <div className="context-item-head">
                      <strong>{item.title}</strong>
                      {item.autoSelected && (
                        <span className="context-auto-chip">Auto</span>
                      )}
                      {item.originalChars && (
                        <span className="context-excerpt-chip small">
                          Excerpt · 2,000 /{' '}
                          {item.originalChars.toLocaleString()} chars
                        </span>
                      )}
                    </div>
                    <span className="muted small context-provenance">
                      {item.sourceDate || 'Unknown date'} ·{' '}
                      {item.provider === 'granola'
                        ? 'From Granola'
                        : item.provider === 'history'
                          ? item.autoSelected
                            ? 'Auto-selected from saved meetings'
                            : 'From a saved meeting'
                          : 'From a file'}
                    </span>
                    <ContextExcerpt text={item.excerpt} title={item.title} />
                    {item.provider === 'granola' && (
                      <GranolaNoteFreshness
                        freshness={updates.freshness.find(
                          (note) => note.sourceId === item.sourceId,
                        )}
                      />
                    )}
                    {item.originalChars && (
                      <p className="context-excerpt-note">
                        Excerpt only: kept first 2,000 of{' '}
                        {item.originalChars.toLocaleString()} characters. The
                        rest of the original note was not imported.
                      </p>
                    )}
                  </div>
                  <div className="context-item-actions">
                    {item.provider === 'history' && bridge.desktop && (
                      <button
                        type="button"
                        className="text-button context-archive-button"
                        aria-label={`Archive ${item.title} (${item.sourceDate || 'Unknown date'}) so it is never auto-selected`}
                        title="Archive (never include again)"
                        disabled={busy || working}
                        onClick={(event) => {
                          focusBeforeRemoval(event.currentTarget);
                          void run(async () => {
                            await setKeptMeetingArchived(item.sourceId, true);
                            onNotice(`Archived “${item.title}”.`);
                          });
                        }}
                      >
                        Archive
                      </button>
                    )}
                    <button
                      type="button"
                      className="icon-button"
                      aria-label={`Remove ${item.title} (${item.sourceDate || 'Unknown date'})`}
                      title="Remove for this session"
                      disabled={busy || working}
                      onClick={(event) => {
                        focusBeforeRemoval(event.currentTarget);
                        void run(() =>
                          bridge.command('remove_context_item', {
                            provider: item.provider,
                            sourceId: item.sourceId,
                          }),
                        );
                      }}
                    >
                      <X size={15} />
                    </button>
                  </div>
                </li>
              ))}
            </ul>
          )}
        </div>
        <div className="context-info-disclosure">
          <button
            type="button"
            className="context-details-toggle"
            aria-expanded={infoOpen}
            aria-controls={infoId}
            onClick={() => setInfoOpen((open) => !open)}
          >
            {infoOpen ? (
              <ChevronDown size={14} aria-hidden="true" />
            ) : (
              <ChevronRight size={14} aria-hidden="true" />
            )}
            Privacy &amp; source details
          </button>
          <div id={infoId} className="context-info-body" hidden={!infoOpen}>
            <p className="muted small">
              Use your written notes or kept meeting notes from past meetings,
              files, or Granola. Transcripts are not used as prior context.
              Imported notes stay in memory for this session and are excluded
              from Markdown exports. Review and approve them separately before
              sending them to a cue provider.
            </p>
            {granola.connected && (
              <p className="muted small connection-terms">
                Granola connected.{' '}
                {granola.tools.includes('get_meetings')
                  ? 'Reads only notes you select (last 30 days)'
                  : 'No note access on this account'}
                {granola.tools.includes('query_granola_meetings')
                  ? ' and answers Suggest from Granola'
                  : ''}
                ; no transcripts or writeback. Disconnect forgets sign-in;
                imported notes stay until removed.
              </p>
            )}
          </div>
        </div>
      </details>
      <dialog
        ref={dialog}
        className="export-dialog context-dialog"
        onCancel={(e) => {
          e.preventDefault();
          cancel();
        }}
        onClose={() => {
          // A native close (a second Escape) must still release the file.
          if (picked) cancel();
        }}
        aria-labelledby="context-pick-title"
        aria-describedby="context-pick-description"
      >
        <div className="dialog-heading">
          <h2 id="context-pick-title">
            Choose notes{picked ? ` from ${picked.fileName}` : ''}
          </h2>
          <button
            className="icon-button"
            aria-label="Close without importing"
            disabled={working && !importing}
            onClick={cancel}
          >
            <X size={20} />
          </button>
        </div>
        <p id="context-pick-description">
          Selected notes stay in memory for this session under Prior context and
          never trigger cues on their own. Sending them to a cue provider needs
          a separate processing review and approval.
        </p>
        {pickedFrom === 'file' && (
          <p className="small muted">
            Choose up to 20 files, 1 MB each and 4 MB total. Tick up to 20 notes
            to import. Source dates are optional; undated references stay
            labeled Unknown date.
          </p>
        )}
        {!!picked?.files?.length && (
          <ul
            className="context-file-results"
            aria-label="Selected file results"
            // Scrolled with the keyboard when it does not fit.
            tabIndex={0}
          >
            {/* Refused files lead, so a short window never hides them below
                the ready ones. */}
            {[
              ...picked.files.filter((file) => file.error),
              ...picked.files.filter((file) => !file.error),
            ].map((file, index) => (
              <li key={index} className={file.error ? 'is-refused' : undefined}>
                <strong>{file.fileName}</strong> ·{' '}
                {file.error
                  ? 'Not read'
                  : `${file.noteCount} ${file.noteCount === 1 ? 'note ready' : 'notes ready'}`}
                {file.error && (
                  <p className="small" role="status">
                    {file.error}
                  </p>
                )}
              </li>
            ))}
          </ul>
        )}
        {pickedFrom === 'history' && (
          <p className="small muted">
            Only your written notes and kept meeting notes are listed, never
            transcripts. Archived notes can be chosen manually. Tick the notes
            you want to review and import; nothing is selected automatically in
            this chooser.
          </p>
        )}
        {pickedFrom === 'granola' && picked && picked.notes.length > 0 && (
          <p className="small">
            Choose up to 10 notes per import. Keep up to 20 in this session.
            Each imported note keeps up to 2,000 characters; longer notes are
            shortened on import.
          </p>
        )}
        {picked && picked.skipped > 0 && (
          <p className="muted small">
            {picked.skipped} more{' '}
            {picked.skipped === 1 ? 'note is' : 'notes are'} not listed
            {pickedFrom === 'granola'
              ? ': Granola returned a partial list, or it exceeds the 200-note chooser limit.'
              : pickedFrom === 'history'
                ? ': only saved meetings with your notes or kept meeting notes (up to 200) are listed.'
                : ': the selected files have repeated IDs or exceed the 200-note review limit.'}
          </p>
        )}
        {picked && picked.notes.length > 1 && (
          <div className="context-choose-all small">
            <span role="status">
              {chosen.length} of {picked.notes.length} selected
            </span>
            <button
              type="button"
              className="text-button"
              disabled={working}
              onClick={() =>
                setChosen(
                  allChosen
                    ? []
                    : picked.notes
                        .slice(0, selectionLimit)
                        .map((note) => note.sourceId),
                )
              }
            >
              {allChosen
                ? 'Clear all'
                : picked.notes.length > selectionLimit
                  ? `Select first ${selectionLimit}`
                  : 'Select all'}
            </button>
          </div>
        )}
        {picked && picked.notes.length === 0 && (
          <p className="context-empty" role="status">
            {pickedFrom === 'granola'
              ? 'No notes came back from Granola for the last 30 days. If you have meetings there from that time, the listing is not working yet; nothing was imported.'
              : pickedFrom === 'history'
                ? emptyHistoryReason
                  ? `${emptyHistoryReason.title} ${emptyHistoryReason.detail} Nothing was imported.`
                  : 'No reusable saved notes could be listed. Review Meetings, or add notes from a file or Granola. Nothing was imported.'
                : 'No readable notes are ready. Review the file results, then cancel and choose other files. Nothing was imported.'}
          </p>
        )}
        <ul className="context-choices">
          {picked?.notes.map((note, index) => (
            <li key={note.sourceId}>
              <label>
                <input
                  type="checkbox"
                  aria-describedby={
                    note.preview ? `context-preview-${index}` : undefined
                  }
                  disabled={
                    working ||
                    (chosen.length >= selectionLimit &&
                      !chosen.includes(note.sourceId))
                  }
                  checked={chosen.includes(note.sourceId)}
                  onChange={(e) =>
                    setChosen((current) =>
                      e.target.checked
                        ? [...current, note.sourceId]
                        : current.filter((id) => id !== note.sourceId),
                    )
                  }
                />
                <span className="context-choice-copy">
                  <strong>{note.title}</strong>
                  {note.fileName && (
                    <span className="muted small">{note.fileName}</span>
                  )}
                  {!note.sourceDate ? (
                    <span className="muted small">Unknown date</span>
                  ) : (
                    <time className="muted small" dateTime={note.sourceDate}>
                      {note.sourceDate}
                    </time>
                  )}
                  {note.originalChars && (
                    <span className="muted small">
                      Shortened on import: keeps first 2,000 of{' '}
                      {note.originalChars.toLocaleString()} characters
                    </span>
                  )}
                  {note.preview && (
                    <span
                      className="context-preview"
                      id={`context-preview-${index}`}
                    >
                      {note.preview}
                    </span>
                  )}
                </span>
              </label>
              {needsDate(note) && (
                <label className="context-date">
                  <span>Source date · optional</span>
                  <input
                    type="date"
                    min="1900-01-01"
                    aria-label={dateLabel(note)}
                    disabled={working}
                    value={dates[note.sourceId] ?? ''}
                    onChange={(e) => {
                      const value = e.target.value;
                      setDates((current) => ({
                        ...current,
                        [note.sourceId]: value,
                      }));
                    }}
                  />
                </label>
              )}
            </li>
          ))}
        </ul>
        {invalidDates > 0 && (
          <p className="small" role="status">
            Enter a valid source date, or clear it to keep the date unknown.
            TalkQTE never uses the import time as the source date.
          </p>
        )}
        {pickError && (
          <p className="export-error" role="alert">
            {pickError}
          </p>
        )}
        {importing && (
          <p role="status">
            Reading selected notes… You can cancel without importing.
          </p>
        )}
        <div className="dialog-actions">
          <button
            className="secondary-button"
            disabled={working && !importing}
            onClick={cancel}
          >
            Cancel
          </button>
          <button
            className="primary-button"
            disabled={working || chosen.length === 0 || invalidDates > 0}
            onClick={importChosen}
          >
            {importing
              ? 'Importing…'
              : `Import ${chosen.length || ''} selected`}
          </button>
        </div>
      </dialog>
    </section>
  );
}
