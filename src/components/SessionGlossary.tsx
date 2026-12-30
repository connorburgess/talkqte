import { useMemo, useLayoutEffect, useRef, useState } from 'react';
import { BookOpen } from 'lucide-react';
import { glossaryMatch } from '../lib/sessionGlossary';
import { dropSecondPress, focusQuietly } from '../lib/secondPress';
import { clockTime, type Segment } from '../lib/types';
import './session-glossary.css';

type Entry = { term: string; definition: string };

// Only the notebook owns these words. Never put them on the meeting snapshot.
export function useSessionGlossary(session?: string) {
  const [store, setStore] = useState<{ session?: string; entries: Entry[] }>({
    entries: [],
  });
  const [lookup, setLookup] = useState<Entry[] | null>(null);
  const origin = useRef<HTMLButtonElement | null>(null);
  const trigger = useRef<HTMLButtonElement>(null);
  useLayoutEffect(() => {
    if (store.session !== session) {
      setStore({ session, entries: [] });
      setLookup(null);
      origin.current = null;
    }
  }, [session, store.session]);

  const entries = session && session === store.session ? store.entries : [];
  function open(button: HTMLButtonElement, matches: Entry[]) {
    origin.current = button;
    setLookup(matches);
  }
  const active = session && session === store.session ? lookup : null;
  return {
    lookingUp: !!active?.length,
    controls: session && (
      <>
        <button
          type="button"
          ref={trigger}
          className="text-button"
          aria-haspopup="dialog"
          onClick={(event) => open(event.currentTarget, [])}
        >
          Glossary
        </button>
        {active && (
          <GlossaryDialog
            entries={active.length ? active : entries}
            readOnly={!!active.length}
            change={(next) => setStore({ session, entries: next })}
            close={() => {
              setLookup(null);
              const button = origin.current;
              focusQuietly(button?.isConnected ? button : trigger.current, {
                preventScroll: true,
              });
              origin.current = null;
            }}
          />
        )}
      </>
    ),
    lineButton(line: Segment) {
      if (!entries.length || line.partial) return null;
      return (
        <LineDefinitions
          entries={entries}
          text={line.text}
          atMs={line.atMs}
          open={open}
        />
      );
    },
  };
}

// Session clock updates should not rescan unchanged speech.
function LineDefinitions({
  entries,
  text,
  atMs,
  open,
}: {
  entries: Entry[];
  text: string;
  atMs: number;
  open: (button: HTMLButtonElement, matches: Entry[]) => void;
}) {
  const matches = useMemo(
    () => entries.filter((entry) => glossaryMatch(text, entry.term)),
    [entries, text],
  );
  if (!matches.length) return null;
  return (
    <button
      type="button"
      className="icon-button transcript-mark"
      aria-haspopup="dialog"
      aria-label={'My definitions at ' + clockTime(atMs)}
      title="My definitions"
      onClick={(event) => open(event.currentTarget, matches)}
    >
      <BookOpen size={15} aria-hidden="true" />
    </button>
  );
}

function GlossaryDialog({
  entries,
  readOnly,
  change,
  close,
}: {
  entries: Entry[];
  readOnly: boolean;
  change: (entries: Entry[]) => void;
  close: () => void;
}) {
  const dialog = useRef<HTMLDialogElement>(null);
  const input = useRef<HTMLInputElement>(null);
  const [editing, setEditing] = useState<Entry | null>(null);
  const [term, setTerm] = useState('');
  const [definition, setDefinition] = useState('');
  const clean = term.trim();
  const full = !editing && entries.length >= 20;
  const duplicate = entries.some(
    (entry) =>
      entry !== editing &&
      entry.term.normalize().length === clean.normalize().length &&
      glossaryMatch(entry.term, clean),
  );
  function edit(entry: Entry | null) {
    setEditing(entry);
    setTerm(entry?.term ?? '');
    setDefinition(entry?.definition ?? '');
    input.current?.focus();
  }
  useLayoutEffect(() => {
    const node = dialog.current!;
    node.showModal();
    input.current?.focus();
    return () => node.close();
  }, []);
  function dismiss() {
    dialog.current?.close();
    close();
  }
  const title = readOnly ? 'My definitions' : 'Glossary';
  return (
    <dialog
      className="export-dialog session-glossary"
      aria-label={title}
      ref={dialog}
      onKeyDown={(event) => {
        if (event.key === 'Escape') event.stopPropagation();
      }}
      onCancel={(event) => {
        event.preventDefault();
        dismiss();
      }}
    >
      <div className="dialog-heading">
        <h2>{title}</h2>
        <button
          type="button"
          className="text-button"
          onClick={(event) => {
            // The page is under the pointer now, with its own buttons.
            dropSecondPress(event.nativeEvent);
            dismiss();
          }}
        >
          Close
        </button>
      </div>
      <div className="glossary-content">
        {!readOnly && (
          <>
            <p className="small muted">
              Only on this device until you stop. Open the book beside a
              matching line to see your definition.
            </p>
            <form
              autoComplete="off"
              spellCheck={false}
              autoCapitalize="none"
              autoCorrect="off"
              onSubmit={(event) => {
                event.preventDefault();
                if (full || !clean || !definition.trim() || duplicate) return;
                const next = { term: clean, definition: definition.trim() };
                change(
                  editing
                    ? entries.map((item) => (item === editing ? next : item))
                    : [next, ...entries],
                );
                edit(null);
              }}
            >
              <label>
                Term
                <input
                  ref={input}
                  required
                  maxLength={64}
                  value={term}
                  onChange={(e) => setTerm(e.target.value)}
                />
              </label>
              {duplicate && (
                <span role="alert">
                  This term already exists. Edit its definition below.
                </span>
              )}
              <label>
                Definition
                <input
                  required
                  maxLength={300}
                  value={definition}
                  onChange={(e) => setDefinition(e.target.value)}
                />
              </label>
              {full && (
                <p role="status">20 terms saved. Remove one to add another.</p>
              )}
              <div className="glossary-actions">
                <button
                  className="primary-button"
                  disabled={full || !clean || !definition.trim() || duplicate}
                >
                  {editing ? 'Save changes' : 'Add term'}
                </button>
                {editing && (
                  <button
                    type="button"
                    className="text-button"
                    onClick={() => edit(null)}
                  >
                    Cancel
                  </button>
                )}
              </div>
            </form>
          </>
        )}
        {entries.map((item) => (
          <div className="glossary-entry" key={item.term}>
            <strong dir="auto">{item.term}</strong>
            <p dir="auto">{item.definition}</p>
            {!readOnly && (
              <div className="glossary-actions">
                <button
                  type="button"
                  className="text-button"
                  aria-label={'Edit ' + item.term}
                  onClick={() => edit(item)}
                >
                  Edit
                </button>
                <button
                  type="button"
                  className="text-button"
                  aria-label={'Remove ' + item.term}
                  onClick={() => {
                    change(entries.filter((other) => item !== other));
                    if (editing === item) edit(null);
                    else input.current?.focus();
                  }}
                >
                  Remove
                </button>
              </div>
            )}
          </div>
        ))}
      </div>
    </dialog>
  );
}
