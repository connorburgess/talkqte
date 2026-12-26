import { useEffect, useRef, useState } from 'react';
import * as bridge from '../lib/bridge';
import {
  clockTime,
  type Snapshot,
  type SpeakerNameList,
  type SpeakerNameProposal,
} from '../lib/types';
import './speaker-name-suggestion.css';

/** One request in flight. Tick revisions are deliberately not dependencies. */
export function useSpeakerNameSuggestions(state: Snapshot | null) {
  const snapshot = useRef(state);
  snapshot.current = state;
  const decision = useRef(0);
  const [result, setResult] = useState<SpeakerNameList | null>(null);
  const [error, setError] = useState('');
  const [retry, setRetry] = useState(0);
  const latest = useRef({
    session: state?.session ?? '',
    revision: state?.speakerNameRevision ?? 0,
    enabled: false,
    retry,
  });
  const inFlight = useRef(false);
  const mounted = useRef(false);
  const enabled = !!state?.live && state.status === 'running';
  // Only one mounted lifetime owns publication, including StrictMode remounts.
  const lifetime = useRef(0);
  useEffect(() => {
    mounted.current = true;
    lifetime.current++;
    return () => {
      mounted.current = false;
      lifetime.current++;
    };
  }, []);
  useEffect(() => {
    latest.current = {
      session: state?.session ?? '',
      revision: state?.speakerNameRevision ?? 0,
      enabled,
      retry,
    };
    setError('');
    if (!enabled) {
      setResult(null);
      return;
    }
    if (inFlight.current) return;
    const load = async () => {
      inFlight.current = true;
      try {
        while (mounted.current && latest.current.enabled) {
          const target = latest.current;
          const owner = lifetime.current;
          try {
            const response = await bridge.speakerNameSuggestions(
              target.session,
            );
            if (
              mounted.current &&
              owner === lifetime.current &&
              target === latest.current
            ) {
              if (
                response.session === target.session &&
                response.revision === target.revision
              )
                setResult(response);
              return;
            }
          } catch {
            if (
              mounted.current &&
              owner === lifetime.current &&
              target === latest.current
            ) {
              setError('Name suggestions could not be loaded.');
              return;
            }
          }
        }
      } finally {
        inFlight.current = false;
      }
    };
    void load();
  }, [state?.session ?? '', state?.speakerNameRevision, enabled, retry]);
  const current =
    enabled &&
    result?.session === state?.session &&
    result.revision === (state?.speakerNameRevision ?? 0);
  return {
    proposals: current ? result.proposals : [],
    respond: async (
      proposal: SpeakerNameProposal,
      session: string,
      accept: boolean,
      side = false,
    ) => {
      const ticket = ++decision.current;
      const owner = lifetime.current;
      const expectedRevision = (snapshot.current?.speakerNameRevision ?? 0) + 1;
      await bridge.command('respond_speaker_name', {
        session,
        candidateId: proposal.id,
        accept,
        ...(side ? { side: true } : {}),
      });
      // Successful publication normally removes the child before invoke resolves.
      // Notebook owns this completion so normal focus return survives that
      // removal, but a retired session/component can never focus a reused ID.
      const returnFocus = (frames: number) => {
        const current = snapshot.current;
        const source = proposal.sources[0];
        // WebKit can run a frame before the page has shown the answer.
        if (
          frames > 0 &&
          (current?.speakerNameRevision ?? 0) < expectedRevision
        ) {
          requestAnimationFrame(() => returnFocus(frames - 1));
          return;
        }
        if (
          !mounted.current ||
          owner !== lifetime.current ||
          ticket !== decision.current ||
          !current?.live ||
          current.status !== 'running' ||
          current.session !== session ||
          (current.speakerNameRevision ?? 0) !== expectedRevision ||
          !source
        )
          return;
        const line = current.transcript.find((line) => line.id === source.id);
        if (
          !line ||
          line.speakerId !== proposal.speakerId ||
          line.text !== source.text ||
          line.atMs !== source.atMs
        )
          return;
        const name = current.speakerNames?.[proposal.speakerId];
        const applied = side
          ? proposal.side === 'ours'
            ? 'Teammate'
            : 'External'
          : proposal.name;
        if (accept ? name !== applied : !!name) return;
        document
          .getElementById(`transcript-line-${source.id}`)
          ?.focus({ preventScroll: true });
      };
      requestAnimationFrame(() => returnFocus(10));
    },
    error,
    retry: () => setRetry((value) => value + 1),
  };
}

export function SpeakerNameSuggestion({
  proposal,
  session,
  onSource,
  onEdit,
  onRespond,
}: {
  proposal: SpeakerNameProposal;
  session: string;
  onSource: (id: string) => void;
  onEdit: () => void;
  onRespond: (accept: boolean, side?: boolean) => Promise<void>;
}) {
  const mounted = useRef(false);
  const operation = useRef(0);
  const identity = `${session}:${proposal.id}`;
  const currentIdentity = useRef(identity);
  currentIdentity.current = identity;
  useEffect(() => {
    mounted.current = true;
    return () => {
      mounted.current = false;
      operation.current++;
    };
  }, [identity]);
  const [saving, setSaving] = useState(false);
  const [error, setError] = useState('');
  const respond = async (accept: boolean, side = false) => {
    if (saving) return;
    const ticket = ++operation.current;
    const current = () =>
      mounted.current &&
      currentIdentity.current === identity &&
      operation.current === ticket;
    setSaving(true);
    setError('');
    try {
      await onRespond(accept, side);
    } catch {
      if (current())
        setError(
          'This suggestion could not be applied. Review the transcript or rename manually.',
        );
    } finally {
      if (current()) setSaving(false);
    }
  };
  const fromMeet = proposal.evidence === 'callApp';
  const shared = proposal.sharedWith ?? [];
  const usable = !proposal.conflicted && shared.length === 0;
  const sideLabel = !usable
    ? null
    : proposal.side === 'ours'
      ? 'Teammate'
      : proposal.side === 'theirs'
        ? 'External'
        : null;
  const sideNote = !sideLabel
    ? ''
    : proposal.side === 'ours'
      ? ' The prepared meeting has an attendee by this name from your organization.'
      : ' The prepared meeting has an attendee by this name from another organization.';
  return (
    <aside
      className="speaker-name-suggestion"
      aria-label={`Name suggestion for Speaker ${proposal.speakerId + 1}`}
    >
      <p>
        {proposal.conflicted ? (
          'Different names appear for this speaker. Rename manually.'
        ) : shared.length > 0 ? (
          <>
            Google Meet showed one name, <strong>{proposal.name}</strong>, for{' '}
            {speakerList([proposal.speakerId, ...shared])}. Name them yourself.
          </>
        ) : (
          <>
            Use <strong>{proposal.name}</strong> for Speaker{' '}
            {proposal.speakerId + 1}?
          </>
        )}
      </p>
      <p className="speaker-name-disclosure">
        {fromMeet
          ? 'Google Meet showed this person speaking during these lines. Speaker attribution may be wrong; confirm before using.'
          : 'Suggested from the transcript. Words and speaker attribution may be wrong; confirm before using.'}
        {sideNote}
      </p>
      {proposal.sources.map((source) => (
        <p className="speaker-name-source" key={source.id}>
          <button
            type="button"
            className="text-button"
            onClick={() => onSource(source.id)}
            aria-label={`${fromMeet ? 'Read line' : 'Read introduction'} at ${clockTime(source.atMs)}`}
          >
            {clockTime(source.atMs)}
          </button>{' '}
          <q>{source.text}</q>
        </p>
      ))}
      <div className="speaker-name-actions">
        {usable && (
          <button
            type="button"
            className="secondary-button"
            disabled={saving}
            onClick={() => void respond(true)}
          >
            Use name
          </button>
        )}
        {sideLabel && (
          <button
            type="button"
            className="secondary-button"
            disabled={saving}
            onClick={() => void respond(true, true)}
          >
            Use {sideLabel}
          </button>
        )}
        <span className="speaker-name-other-actions">
          <button
            type="button"
            className="text-button"
            disabled={saving}
            onClick={onEdit}
          >
            Rename manually
          </button>
          <button
            type="button"
            className="text-button"
            disabled={saving}
            onClick={() => void respond(false)}
          >
            Dismiss name suggestion
          </button>
        </span>
      </div>
      {error && (
        <p role="alert" className="transcript-speaker-error">
          {error}
        </p>
      )}
    </aside>
  );
}

/** "Speakers 2 and 3", "Speakers 1, 2 and 4". */
function speakerList(ids: number[]): string {
  const numbers = [...new Set(ids)].sort((a, b) => a - b).map((id) => id + 1);
  if (numbers.length < 2) return `Speaker ${numbers[0] ?? ''}`;
  return `Speakers ${numbers.slice(0, -1).join(', ')} and ${numbers[numbers.length - 1]}`;
}
