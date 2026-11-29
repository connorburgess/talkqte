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
    error,
    retry: () => setRetry((value) => value + 1),
  };
}

export function SpeakerNameSuggestion({
  proposal,
  session,
  onSource,
  onEdit,
  onResolved,
}: {
  proposal: SpeakerNameProposal;
  session: string;
  onSource: (id: string) => void;
  onEdit: () => void;
  onResolved: () => void;
}) {
  const [saving, setSaving] = useState(false);
  const [error, setError] = useState('');
  const respond = async (accept: boolean) => {
    if (saving) return;
    setSaving(true);
    setError('');
    try {
      await bridge.command('respond_speaker_name', {
        session,
        candidateId: proposal.id,
        accept,
      });
      onResolved();
    } catch {
      setError(
        'This suggestion could not be applied. Review the transcript or rename manually.',
      );
    } finally {
      setSaving(false);
    }
  };
  return (
    <aside
      className="speaker-name-suggestion"
      aria-label={`Name suggestion for Speaker ${proposal.speakerId + 1}`}
    >
      <p>
        {proposal.conflicted ? (
          'Different names appear for this speaker. Rename manually.'
        ) : (
          <>
            Use <strong>{proposal.name}</strong> for Speaker{' '}
            {proposal.speakerId + 1}?
          </>
        )}
      </p>
      <p className="speaker-name-disclosure">
        Suggested from the transcript. Words and speaker attribution may be
        wrong; confirm before using.
      </p>
      {proposal.sources.map((source) => (
        <p className="speaker-name-source" key={source.id}>
          <button
            type="button"
            className="text-button"
            onClick={() => onSource(source.id)}
            aria-label={`Read introduction at ${clockTime(source.atMs)}`}
          >
            {clockTime(source.atMs)}
          </button>{' '}
          <q>{source.text}</q>
        </p>
      ))}
      <div className="speaker-name-actions">
        {!proposal.conflicted && (
          <button
            type="button"
            className="secondary-button"
            disabled={saving}
            onClick={() => void respond(true)}
          >
            Use name
          </button>
        )}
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
      </div>
      {error && (
        <p role="alert" className="transcript-speaker-error">
          {error}
        </p>
      )}
    </aside>
  );
}
