import {
  useCallback,
  useEffect,
  useId,
  useLayoutEffect,
  useRef,
  useState,
} from 'react';
import { Pause, Play, X } from 'lucide-react';
import {
  COMMITMENT_EXISTS_MESSAGE,
  failure,
  fromMarkedLine,
  keepLineCommitment,
  LINE_COMMITMENT_TWIN_MESSAGE,
  listMeetingCommitments,
  removeMeetingCommitment,
  type CommitmentRecord,
  type KeptLine,
  type KeptMeeting,
} from '../lib/meetingHistory';
import {
  MAX_COMMITMENT_DUE_CHARS,
  MAX_COMMITMENT_OWNER_CHARS,
  normalizeCorrection,
} from '../lib/commitments';
import { dropHeldPresses, dropSecondPress } from '../lib/secondPress';
import { lineSpeaker } from '../lib/speakerMerges';
import { clockTime } from '../lib/types';
import './meeting-commitments.css';
import './saved-marks.css';

/** As long as lib/secondPress.ts ignores a second click in the same place. */
const SETTLE_MS = 500;

/** How long focus is put back where it was after a read took it away. */
const REFOCUS_MS = 2_000;

const FORM_LINE_CHANGED =
  'That line changed while you were typing, so its form was closed and what you typed is gone. The page now shows the meeting as it is saved.';
const LINE_CHANGED =
  'That line changed since this page was read, so nothing was kept and what you typed is gone. The page now shows the meeting as it is saved.';

/** The line a commitment was made from, when it is this line of the page. */
const lineOf = (record: CommitmentRecord, transcript: KeptLine[]) => {
  const [source] = record.sources;
  if (record.needsReconfirmation || source?.kind !== 'transcript') return;
  const line = transcript[source.lineIndex];
  return line &&
    !line.echo &&
    line.atMs === source.atMs &&
    line.text === source.text
    ? source.lineIndex
    : undefined;
};

/** What the status line says after the person's last step. */
type Said =
  | { kind: 'unmarked'; index: number; line: KeptLine; lines: number }
  | { kind: 'kept'; record: CommitmentRecord }
  | { kind: 'text'; text: string };

interface Form {
  index: number;
  /** The line as the form's row showed it. */
  line: KeptLine;
  owner: string;
  due: string;
  missing?: boolean;
  error?: string;
}

/** The lines the person marked, in a saved meeting, and the commitments they
 * made from them. A mark alone is only a mark: nothing here says a line is a
 * commitment before the person keeps it as one and types who it is for. */
export function SavedMarks({
  meeting,
  busy,
  refreshKey,
  change,
  reread,
  jump,
  canPlay,
  playing,
  toggleAudio,
}: {
  meeting: KeptMeeting;
  busy: boolean;
  /** Changes when saved history changed anywhere. */
  refreshKey?: number;
  /** Resolves to a message when the mark was left as it is. */
  change: (index: number, marked: boolean) => Promise<string | undefined>;
  /** Reads the meeting again; null when it could not be read. */
  reread: () => Promise<KeptMeeting | null>;
  jump: (index: number) => void;
  canPlay: (atMs: number) => boolean;
  /** What the player was asked to play, while it plays. */
  playing: string | null;
  toggleAudio: (turnId: string, atMs: number, active: boolean) => void;
}) {
  const id = useId();
  const section = useRef<HTMLElement>(null);
  const { revision, transcript } = meeting;
  // A mark does not raise the revision, so a read that began before a change
  // here can arrive after it and look just as new. What was changed holds.
  const [changed, setChanged] = useState({
    revision,
    marks: new Map<number, boolean>(),
  });
  const [said, setSaid] = useState<Said | null>(null);
  const [refused, setRefused] = useState<{
    index?: number;
    message: string;
  } | null>(null);
  // The commitments made from this meeting's lines. They are not part of the
  // meeting as it is opened, and no action is offered before they are read.
  const [kept, setKept] = useState<CommitmentRecord[] | 'unread' | 'failed'>(
    'unread',
  );
  const [form, setForm] = useState<Form | null>(null);
  const [writing, setWriting] = useState(false);
  // Set before the page renders again, so one press starts one write.
  const writes = useRef(false);
  // A commitment does not raise the revision either. Every read is numbered
  // and only the newest is shown. Each write ends by reading again, so a
  // read that began before the write ended is never shown after it.
  const reads = useRef(0);
  const here = useRef(true);
  const focusNext = useRef<string | null>(null);
  const keysQuietUntil = useRef(0);
  /** The click that pressed Keep commitment; Enter in a field has none. */
  const lastPress = useRef<Event | null>(null);

  useEffect(() => {
    here.current = true;
    return () => {
      here.current = false;
    };
  }, []);

  const read = useCallback(async () => {
    const mine = ++reads.current;
    let records: CommitmentRecord[] | null = null;
    try {
      const listing = await listMeetingCommitments({
        meetingId: meeting.id,
        includeStale: true,
      });
      if (listing.availability === 'on')
        records = listing.commitments.filter(fromMarkedLine);
    } catch {
      // Said below, in the section.
    }
    if (here.current && mine === reads.current) setKept(records ?? 'failed');
    return records;
  }, [meeting.id]);
  useEffect(() => {
    void read();
  }, [read, revision]);

  // Saved history changed somewhere: a line of this meeting may no longer be
  // as this page shows it. The meeting and its commitments are both read
  // again, and until both have answered no row says it is a commitment and
  // none offers to become one, so a commitment is never shown beside words
  // its line no longer has.
  const [readFor, setReadFor] = useState(refreshKey);
  const asked = useRef(refreshKey);
  const again = useRef(reread);
  again.current = reread;
  const typing = useRef<Form | null>(null);
  useEffect(() => {
    if (asked.current === refreshKey) return;
    asked.current = refreshKey;
    void Promise.all([again.current(), read()]).then(([fresh]) => {
      if (!here.current || asked.current !== refreshKey) return;
      // Without the meeting nothing here can be checked against its lines.
      if (!fresh) setKept('failed');
      // A form whose line is not as it was goes, and what was typed with
      // it. That is said, not left to be noticed.
      const typed = typing.current;
      const line = typed && fresh?.transcript[typed.index];
      if (
        typed &&
        fresh &&
        !(
          line?.marked &&
          !line.echo &&
          line.atMs === typed.line.atMs &&
          line.text === typed.line.text
        )
      ) {
        // Focus was in the form, which is no longer there.
        if (section.current?.querySelector('form:focus-within'))
          focusNext.current = 'h2';
        setForm(null);
        setRefused({ message: FORM_LINE_CHANGED });
      }
      setReadFor(refreshKey);
    });
  }, [read, refreshKey]);
  const held = readFor !== refreshKey;

  const changes = changed.revision === revision ? changed.marks : undefined;
  const marks = transcript.flatMap((line, index) =>
    !line.echo && (changes?.get(index) ?? line.marked) ? [{ line, index }] : [],
  );
  const all = Array.isArray(kept) ? kept : [];
  // Held: no line is said to be a commitment. The rows for lines no longer
  // found say nothing about a line on this page, so they stay.
  const records = held ? [] : all;
  const keptAt = new Map<number, CommitmentRecord>();
  for (const record of records) {
    const index = lineOf(record, transcript);
    if (index !== undefined) keptAt.set(index, record);
  }
  const notFound = all.filter((record) => record.needsReconfirmation);

  // The line is known by its place, so Undo ends if the transcript changes.
  const removed = said?.kind === 'unmarked' ? said : null;
  const now = removed && transcript[removed.index];
  const undo =
    removed &&
    transcript.length === removed.lines &&
    now?.atMs === removed.line.atMs &&
    now.text === removed.line.text
      ? removed
      : null;
  // Undo of a commitment ends once its line is no longer as it was kept. It
  // cannot be corrected or closed meanwhile: that is done in Commitments,
  // and leaving the meeting for it ends this section.
  // The sentence holds none of the line's words, so it stays while the
  // meeting is read again and is not announced a second time.
  const keptNow =
    said?.kind === 'kept'
      ? all.find(
          (record) =>
            record.id.actionId === said.record.id.actionId &&
            lineOf(record, transcript) !== undefined,
        )
      : undefined;
  // The form belongs to one line, and goes when that line is not there.
  const formLine = form && transcript[form.index];
  typing.current = form;
  const formLineHolds =
    !!form &&
    formLine?.atMs === form.line.atMs &&
    formLine.text === form.line.text &&
    marks.some(({ index }) => index === form.index);
  const open = formLineHolds && !keptAt.has(form.index) ? form : null;
  // Whether focus is in the form as the page is about to be drawn. The form
  // can be taken away by this very draw, when the meeting answers before the
  // commitments do. Focus then falls to the body, and nothing says afterwards
  // where it was.
  const focusInForm = useRef(false);
  focusInForm.current = !!section.current?.querySelector('form:focus-within');

  // Where focus was last put. A tag or an action is taken away while the
  // meeting is read again and comes back when it has answered. Focus that
  // was on it, or was to go to it, is put there then, unless the person has
  // moved on meanwhile.
  const wanted = useRef<{
    target: string;
    until: number;
    /** What had focus when the target was not there to take it. */
    waitingFrom?: Element | null;
  } | null>(null);
  useLayoutEffect(() => {
    const now = document.activeElement;
    // This draw took away a form whose line changed, and the focus with it.
    // Focus the person had put anywhere else is left there.
    if (
      form &&
      !formLineHolds &&
      focusInForm.current &&
      !focusNext.current &&
      (!now || now === document.body)
    )
      focusNext.current = 'h2';
    const last = wanted.current;
    const back =
      last &&
      performance.now() < last.until &&
      (!now ||
        now === document.body ||
        ('waitingFrom' in last && now === last.waitingFrom))
        ? last.target
        : null;
    const target = focusNext.current ?? back;
    if (!target) return;
    const next = section.current?.querySelector<HTMLElement>(target);
    if (focusNext.current) {
      // A new place for focus. If it is not there yet, it waits for it.
      focusNext.current = null;
      wanted.current = {
        target,
        until: performance.now() + REFOCUS_MS,
        ...(next ? {} : { waitingFrom: now }),
      };
    } else if (next && last) wanted.current = { target, until: last.until };
    next?.focus();
  });

  const row = (index: number) => `[data-mark-index="${index}"]`;
  const idle = () => !busy && !writes.current;
  /** A press that follows a change too soon to have been meant for it. */
  const meant = (event: React.MouseEvent) =>
    event.detail > 0 || performance.now() >= keysQuietUntil.current;
  /** Call when a write has changed what is under the pointer and the
   * keyboard focus: a second click in the same place, and a key pressed too
   * soon to have been meant for what is there now, do nothing. */
  const settled = (press?: Event) => {
    keysQuietUntil.current = performance.now() + SETTLE_MS;
    if (press) dropSecondPress(press);
  };

  const set = async (index: number, marked: boolean, press: Event) => {
    if (!idle()) return;
    setRefused(null);
    const message = await change(index, marked);
    if (message) return setRefused({ index, message });
    setChanged((last) => ({
      revision,
      marks: new Map(last.revision === revision ? last.marks : []).set(
        index,
        marked,
      ),
    }));
    setSaid(
      marked
        ? null
        : {
            kind: 'unmarked',
            index,
            line: transcript[index],
            lines: transcript.length,
          },
    );
    if (form?.index === index) setForm(null);
    // The next row, or Undo, is now where this one's button was.
    settled(press);
    focusNext.current = marked
      ? `${row(index)} .saved-mark-line`
      : '.saved-marks-undo';
  };

  /** One write at a time; `run` resolves to what to do once it is over. */
  const write = async (run: () => Promise<void>) => {
    if (!idle()) return;
    writes.current = true;
    setWriting(true);
    try {
      await run();
    } finally {
      writes.current = false;
      if (here.current) setWriting(false);
    }
  };

  const openForm = (index: number, line: KeptLine) => {
    if (!idle()) return;
    if (open?.index === index) {
      // A second press of the same action: the form is there already.
      section.current
        ?.querySelector<HTMLElement>(`${row(index)} input`)
        ?.focus();
      return;
    }
    setRefused(null);
    setForm({ index, line, owner: '', due: '' });
    focusNext.current = `${row(index)} input`;
  };

  const closeForm = (index: number) => {
    setForm(null);
    focusNext.current = `${row(index)} .saved-mark-keep`;
  };

  const keep = (press?: Event) => {
    if (!open || !idle()) return;
    const { index, line } = open;
    const correction = normalizeCorrection(open);
    if (!correction.owner) {
      setForm({ ...open, missing: true, error: undefined });
      focusNext.current = `${row(index)} input`;
      return;
    }
    void write(async () => {
      try {
        const record = await keepLineCommitment({
          meetingId: meeting.id,
          lineIndex: index,
          atMs: line.atMs,
          text: line.text,
          correction,
        });
        if (!here.current) return;
        setKept((last) => [
          ...(Array.isArray(last) ? last : []).filter(
            (item) => item.id.actionId !== record.id.actionId,
          ),
          record,
        ]);
        setForm(null);
        setRefused(null);
        setSaid({ kind: 'kept', record });
        // The line, not Undo: a key still held must not take it back.
        focusNext.current = `${row(index)} .saved-mark-line`;
        // The form is gone, and another row's control is under the pointer.
        settled(press);
        void read();
      } catch (problem) {
        const message = failure(problem, 'The commitment could not be kept.');
        // Read again, so that what is said and the next try are against
        // what is saved now.
        const [fresh, list] = await Promise.all([reread(), read()]);
        if (!here.current) return;
        const saved = fresh?.transcript[index];
        if (!fresh) return setForm({ ...open, missing: false, error: message });
        if (
          !saved?.marked ||
          saved.echo ||
          saved.atMs !== line.atMs ||
          saved.text !== line.text
        ) {
          setForm(null);
          setRefused({ message: LINE_CHANGED });
          focusNext.current = 'h2';
          return;
        }
        const already = list?.find(
          (item) => lineOf(item, fresh.transcript) === index,
        );
        if (already) {
          setForm(null);
          setSaid({
            kind: 'text',
            text: `This line already has a commitment for ${already.correction.owner}. It is listed in Commitments.`,
          });
          focusNext.current = `${row(index)} .saved-mark-line`;
          return;
        }
        // Rust's sentence for this is about an item confirmed from notes.
        let error =
          message === COMMITMENT_EXISTS_MESSAGE
            ? 'This line already has a commitment. Open the meeting again to see it.'
            : message;
        if (message === LINE_COMMITMENT_TWIN_MESSAGE && list) {
          // The one in the way is on the other line, or is one whose line
          // is no longer found. Say where it can be removed.
          const twin = list.find((item) => {
            const [source] = item.sources;
            return (
              source?.kind === 'transcript' &&
              source.atMs === line.atMs &&
              source.text === line.text
            );
          });
          const lost = list.filter((item) => item.needsReconfirmation).length;
          if (twin)
            error += ` It is for ${twin.correction.owner}, under ${
              twin.status === 'open' ? 'Open' : 'Closed'
            } in Meetings → Commitments.`;
          else if (lost === 1)
            error +=
              ' It is the commitment below whose line is no longer found.';
          else if (lost > 1)
            error += ` It is one of the ${lost} commitments below whose line is no longer found. TalkQTE cannot tell which.`;
        }
        setForm({ ...open, missing: false, error });
        focusNext.current = `${row(index)} input`;
      }
    });
  };

  /** Removes a commitment; `after` runs when it is gone. */
  const removeCommitment = (
    record: CommitmentRecord,
    press: Event,
    after: () => void,
  ) =>
    write(async () => {
      try {
        await removeMeetingCommitment(record.id, record.meetingRevision);
        if (!here.current) return;
        setKept((last) =>
          Array.isArray(last)
            ? last.filter((item) => item.id.actionId !== record.id.actionId)
            : last,
        );
        setRefused(null);
        setSaid({
          kind: 'text',
          text: `Commitment for ${record.correction.owner} removed.`,
        });
        after();
        settled(press);
        void read();
      } catch (problem) {
        await read();
        if (!here.current) return;
        setRefused({
          message: failure(problem, 'That commitment could not be removed.'),
        });
      }
    });

  const says = undo || keptNow || said?.kind === 'text';
  const unreadable = kept === 'failed' && !held;
  if (!marks.length && !notFound.length && !says && !refused && !unreadable)
    return null;
  const anyPlays = marks.some(({ line }) => canPlay(line.atMs));
  const off = busy || writing;
  const alert = refused && (
    <p role="alert" className="saved-marks-refused">
      {refused.message}
    </p>
  );
  return (
    <section
      ref={section}
      // Focus moved by the person, not taken away: nothing is put back.
      onBlur={(event) => {
        if (event.relatedTarget) wanted.current = null;
      }}
      onKeyDown={dropHeldPresses}
      className="history-section saved-marks"
      aria-labelledby={`${id}-heading`}
    >
      <h2 id={`${id}-heading`} tabIndex={-1}>
        Marks ({marks.length})
      </h2>
      {undo && (
        <p role="status" className="history-help">
          <span id={`${id}-said`}>
            Mark at {clockTime(undo.line.atMs)} removed.
            {keptAt.has(undo.index) && ' Its commitment stays in Commitments.'}
          </span>{' '}
          <button
            type="button"
            className="text-button saved-marks-undo"
            aria-describedby={`${id}-said`}
            aria-disabled={off}
            onClick={(event) => {
              if (meant(event)) void set(undo.index, true, event.nativeEvent);
            }}
          >
            Undo
          </button>
        </p>
      )}
      {keptNow && (
        <p role="status" className="history-help">
          <span id={`${id}-said`}>
            Kept as a commitment for {keptNow.correction.owner}. It is listed in
            Commitments.
          </span>{' '}
          <button
            type="button"
            className="text-button saved-marks-undo"
            aria-describedby={`${id}-said`}
            aria-disabled={off}
            onClick={(event) => {
              if (!meant(event)) return;
              const index = lineOf(keptNow, transcript);
              void removeCommitment(keptNow, event.nativeEvent, () => {
                focusNext.current = `${row(index!)} .saved-mark-keep`;
              });
            }}
          >
            Undo
          </button>
        </p>
      )}
      {said?.kind === 'text' && (
        <p role="status" className="history-help">
          {said.text}
        </p>
      )}
      {unreadable && (
        <p className="history-help">
          {marks.length > 0
            ? 'Commitments made from these lines could not be read, so none can be kept here now.'
            : 'Commitments made from this meeting’s marked lines could not be read, so none is shown here now.'}
        </p>
      )}
      {(refused?.index === undefined ||
        !marks.some(({ index }) => index === refused.index)) &&
        alert}
      {(marks.length > 0 || notFound.length > 0) && (
        <ul>
          {marks.map(({ line, index }) => {
            const time = clockTime(line.atMs);
            const speaker = lineSpeaker(
              line,
              meeting.speakerNames,
              meeting.speakerMerges,
            );
            const turnId = `mark-${index}`;
            const active = playing === turnId;
            const PlayIcon = active ? Pause : Play;
            const record = keptAt.get(index);
            const forming = open?.index === index ? open : null;
            return (
              <li key={index} data-mark-index={index}>
                <div className="saved-mark-row">
                  {canPlay(line.atMs) ? (
                    <button
                      type="button"
                      className="icon-button"
                      aria-label={`${active ? 'Pause' : 'Play from'} ${time}`}
                      title={active ? 'Pause' : 'Play from here'}
                      onClick={() => toggleAudio(turnId, line.atMs, active)}
                    >
                      <PlayIcon size={16} aria-hidden="true" />
                    </button>
                  ) : (
                    anyPlays && <span className="saved-mark-no-play" />
                  )}
                  <button
                    type="button"
                    className="saved-mark-line"
                    onClick={(event) => {
                      if (meant(event)) jump(index);
                    }}
                  >
                    <time>{time}</time>
                    <span>
                      {speaker && <strong>{speaker}</strong>} {line.text}
                    </span>
                  </button>
                  <div className="saved-mark-does">
                    {record ? (
                      <span className="saved-mark-kept">
                        {/* A long name gives way; whether it is open stays. */}
                        <span>Commitment · {record.correction.owner}</span>
                        {` · ${record.status === 'open' ? 'Open' : 'Closed'}`}
                      </span>
                    ) : (
                      Array.isArray(kept) &&
                      !held && (
                        <button
                          type="button"
                          className="text-button saved-mark-keep"
                          aria-label={`Keep as commitment: line at ${time}`}
                          aria-expanded={!!forming}
                          aria-disabled={off}
                          onClick={(event) => {
                            if (meant(event)) openForm(index, line);
                          }}
                        >
                          Keep as commitment
                        </button>
                      )
                    )}
                    <button
                      type="button"
                      className="icon-button"
                      aria-label={`Remove mark at ${time}`}
                      title="Remove mark"
                      aria-disabled={off}
                      onClick={(event) => {
                        if (meant(event))
                          void set(index, false, event.nativeEvent);
                      }}
                    >
                      <X size={16} aria-hidden="true" />
                    </button>
                  </div>
                </div>
                {forming && (
                  <form
                    className="commitment-form saved-mark-form"
                    aria-label={`Keep the line at ${time} as a commitment`}
                    noValidate
                    onSubmit={(event) => {
                      event.preventDefault();
                      const press = lastPress.current;
                      lastPress.current = null;
                      keep(press ?? undefined);
                    }}
                    onKeyDown={(event) => {
                      if (event.key !== 'Escape' || !idle()) return;
                      event.preventDefault();
                      closeForm(index);
                    }}
                  >
                    <div className="commitment-form-grid">
                      <label className="history-field">
                        Owner
                        <input
                          type="text"
                          value={forming.owner}
                          maxLength={MAX_COMMITMENT_OWNER_CHARS}
                          autoComplete="off"
                          aria-required="true"
                          aria-invalid={forming.missing || undefined}
                          aria-describedby={`${id}-who`}
                          readOnly={writing}
                          onChange={(event) =>
                            setForm({
                              ...forming,
                              owner: event.target.value,
                              missing: false,
                            })
                          }
                        />
                      </label>
                      <label className="history-field">
                        Due (optional)
                        <input
                          type="text"
                          value={forming.due}
                          maxLength={MAX_COMMITMENT_DUE_CHARS}
                          autoComplete="off"
                          readOnly={writing}
                          onChange={(event) =>
                            setForm({ ...forming, due: event.target.value })
                          }
                        />
                      </label>
                    </div>
                    <p id={`${id}-who`} className="history-help">
                      {forming.missing ? (
                        <strong className="saved-mark-missing">
                          Type who this is for.
                        </strong>
                      ) : (
                        'You are keeping this line as a commitment. TalkQTE has not checked what the line means.'
                      )}
                    </p>
                    {forming.error && (
                      <p role="alert" className="commitment-error">
                        {forming.error}
                      </p>
                    )}
                    <div className="commitment-actions">
                      <button
                        type="submit"
                        className="primary-button"
                        aria-disabled={off}
                        onClick={(event) => {
                          lastPress.current = event.nativeEvent;
                        }}
                      >
                        {writing ? 'Keeping…' : 'Keep commitment'}
                      </button>
                      <button
                        type="button"
                        className="secondary-button"
                        aria-disabled={off}
                        onClick={(event) => {
                          if (!idle()) return;
                          dropSecondPress(event.nativeEvent);
                          closeForm(index);
                        }}
                      >
                        Cancel
                      </button>
                    </div>
                  </form>
                )}
                {refused?.index === index && alert}
              </li>
            );
          })}
          {notFound.map((record, at) => {
            const { owner, due, text } = record.correction;
            return (
              <li
                key={record.id.actionId}
                className="saved-marks-lost"
                data-lost={record.id.actionId}
              >
                <div className="saved-mark-lost">
                  <p>
                    A commitment for {owner} was made from a line that is no
                    longer in this transcript as you marked it, so its words are
                    not shown. It is left out of Commitments. Removing it cannot
                    be undone.
                  </p>
                  {(due || text) && (
                    <p className="history-help">
                      {[text && `Your wording: ${text}`, due && `Due ${due}`]
                        .filter(Boolean)
                        .join(' · ')}
                    </p>
                  )}
                </div>
                <button
                  type="button"
                  className="secondary-button"
                  aria-label={`Remove commitment for ${owner}`}
                  aria-disabled={off}
                  onClick={(event) => {
                    if (!meant(event)) return;
                    // The next such row comes under the pointer.
                    const next = notFound[at + 1] ?? notFound[at - 1];
                    void removeCommitment(record, event.nativeEvent, () => {
                      focusNext.current = next
                        ? `[data-lost="${next.id.actionId}"] button`
                        : 'h2';
                    });
                  }}
                >
                  Remove commitment
                </button>
              </li>
            );
          })}
        </ul>
      )}
    </section>
  );
}
