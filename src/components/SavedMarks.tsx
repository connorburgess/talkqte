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
import { dropSecondPress } from '../lib/secondPress';
import { lineSpeaker } from '../lib/speakerMerges';
import { clockTime } from '../lib/types';
import './meeting-commitments.css';
import './saved-marks.css';

/** As long as lib/secondPress.ts ignores a second click in the same place. */
const SETTLE_MS = 500;

const LINE_CHANGED =
  'That line changed since this page was read, so nothing was kept. The page now shows the meeting as it is saved.';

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
  // A commitment does not raise the revision either. Every read is numbered,
  // and a write moves the number on when it starts and when it ends, so a
  // read that began before the write ended is never shown.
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
  }, [read, revision, refreshKey]);

  const changes = changed.revision === revision ? changed.marks : undefined;
  const marks = transcript.flatMap((line, index) =>
    !line.echo && (changes?.get(index) ?? line.marked) ? [{ line, index }] : [],
  );
  const records = Array.isArray(kept) ? kept : [];
  const keptAt = new Map<number, CommitmentRecord>();
  for (const record of records) {
    const index = lineOf(record, transcript);
    if (index !== undefined) keptAt.set(index, record);
  }
  const notFound = records.filter((record) => record.needsReconfirmation);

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
  // Undo of a commitment ends once it is no longer as it was kept.
  const keptNow =
    said?.kind === 'kept'
      ? records.find(
          (record) =>
            record.id.actionId === said.record.id.actionId &&
            record.updatedAtMs === said.record.updatedAtMs &&
            lineOf(record, transcript) !== undefined,
        )
      : undefined;
  // The form belongs to one line, and goes when that line is not there.
  const formLine = form && transcript[form.index];
  const open =
    form &&
    formLine?.atMs === form.line.atMs &&
    formLine.text === form.line.text &&
    marks.some(({ index }) => index === form.index) &&
    !keptAt.has(form.index)
      ? form
      : null;

  useLayoutEffect(() => {
    const target = focusNext.current;
    if (!target) return;
    focusNext.current = null;
    section.current?.querySelector<HTMLElement>(target)?.focus();
  });

  const row = (index: number) => `[data-mark-index="${index}"]`;
  const idle = () => !busy && !writes.current;
  /** A press that follows a change too soon to have been meant for it. */
  const meant = (event: React.MouseEvent) =>
    event.detail > 0 || performance.now() >= keysQuietUntil.current;
  const noRepeat = (event: React.KeyboardEvent) => {
    // A held key repeats onto whatever takes focus.
    if (event.repeat) event.preventDefault();
  };
  /** Call when a write has changed what is under the pointer and the
   * keyboard focus: a second click in the same place, and a key pressed too
   * soon to have been meant for what is there now, do nothing. */
  const settled = (press?: Event) => {
    keysQuietUntil.current = performance.now() + SETTLE_MS;
    if (press) dropSecondPress(press);
  };

  const set = async (index: number, marked: boolean) => {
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
    focusNext.current = marked
      ? `${row(index)} .saved-mark-line`
      : '.saved-marks-undo';
  };

  /** One write at a time; `run` resolves to what to do once it is over. */
  const write = async (run: () => Promise<void>) => {
    if (!idle()) return;
    writes.current = true;
    setWriting(true);
    reads.current += 1;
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
        reads.current += 1;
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
        reads.current += 1;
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
        let error = message;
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
          if (twin)
            error += ` It is for ${twin.correction.owner}, in Meetings → Commitments.`;
          else if (list.some((item) => item.needsReconfirmation))
            error +=
              ' It is one of the commitments below whose line is no longer found.';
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
        reads.current += 1;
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
        reads.current += 1;
        await read();
        if (!here.current) return;
        setRefused({
          message: failure(problem, 'That commitment could not be removed.'),
        });
      }
    });

  const says = undo || keptNow || said?.kind === 'text';
  if (!marks.length && !notFound.length && !says && !refused) return null;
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
            onClick={() => void set(undo.index, true)}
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
            onKeyDown={noRepeat}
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
      {kept === 'failed' && marks.length > 0 && (
        <p className="history-help">
          Commitments made from these lines could not be read, so none can be
          kept here now.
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
                    onKeyDown={noRepeat}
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
                      Array.isArray(kept) && (
                        <button
                          type="button"
                          className="text-button saved-mark-keep"
                          aria-label={`Keep as commitment: line at ${time}`}
                          aria-expanded={!!forming}
                          aria-disabled={off}
                          onKeyDown={noRepeat}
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
                      onClick={() => void set(index, false)}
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
                        Who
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
                    not shown. It is left out of Commitments.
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
                  onKeyDown={noRepeat}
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
