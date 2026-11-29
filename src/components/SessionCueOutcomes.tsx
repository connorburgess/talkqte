import { useId } from 'react';
import {
  cueOutcomeCounts,
  cueOutcomeIssue,
  cueOutcomeMessage,
  validatedCueOutcomes,
} from '../lib/cueOutcomes';
import './session-cue-outcomes.css';

/** Content-free engine outcomes, read on demand; never a provider usage bill. */
export function SessionCueOutcomes({
  value,
  saved = false,
  headingLevel = 3,
}: {
  value: unknown;
  saved?: boolean;
  headingLevel?: 2 | 3;
}) {
  const id = useId();
  const outcomes = validatedCueOutcomes(value);
  const Heading = headingLevel === 2 ? 'h2' : 'h3';
  const issue = outcomes && cueOutcomeIssue(outcomes);
  return (
    <section className="session-cue-outcomes" aria-labelledby={`${id}-heading`}>
      <Heading id={`${id}-heading`}>Session cue outcomes</Heading>
      <p className="session-cue-outcome-message">
        {cueOutcomeMessage(outcomes)}
      </p>
      {!outcomes ? (
        <p className="small muted">
          Older builds may not retain these details. An empty cue list does not
          mean the model chose quiet.
        </p>
      ) : (
        <>
          {outcomes.registered &&
            outcomes.dispatched === 0 &&
            outcomes.blocked === 0 && (
              <p className="small muted">
                This does not identify why no request was queued. Processing
                permission and eligible speech are separate requirements.
              </p>
            )}
          {issue && <p className="small">Last stopping issue: {issue}</p>}
          {(outcomes.errors > 0 || outcomes.blocked > 0) && (
            <p className="small muted">
              Review provider and processing settings before another session.
              This view does not retry requests.
            </p>
          )}
          <details className="session-cue-outcome-details">
            <summary>Review outcome counts</summary>
            <dl>
              {cueOutcomeCounts.map(([key, label]) => (
                <div key={key}>
                  <dt>{label}</dt>
                  <dd>{outcomes[key]}</dd>
                </div>
              ))}
            </dl>
          </details>
        </>
      )}
      <p className="small muted">
        {saved
          ? 'Outcome details apply only to this saved meeting. '
          : 'For the session shown when you refreshed diagnostics. '}
        Queued requests are not a bill or proof of a provider call. Accepted
        cues do not establish that they were seen or useful.
      </p>
    </section>
  );
}
