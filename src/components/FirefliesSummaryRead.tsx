import type {
  CatalogEntryView,
  FirefliesBodyRead,
} from '../lib/integrationCatalog';

/** Kept in step with `fireflies_host::MAX_BODY_READ_CHARS`. */
export const FIREFLIES_SUMMARY_READ_MAX_CHARS = 20_000;

export type FirefliesSummaryReadState =
  | { phase: 'idle' }
  | { phase: 'confirm'; key: string }
  | { phase: 'reading'; key: string }
  | { phase: 'read'; key: string; result: FirefliesBodyRead }
  | { phase: 'failed'; key: string; message: string; refresh: boolean }
  | { phase: 'retired'; key: string; reason: string };

const SECTION_LABELS: Record<string, string> = {
  overview: 'Overview',
  short_summary: 'Short summary',
  action_items: 'Action items',
  outline: 'Outline',
  shorthand_bullet: 'Shorthand bullets',
  bullet_gist: 'Bullet gist',
  gist: 'Gist',
  short_overview: 'Short overview',
  notes: 'Notes',
  topics_discussed: 'Topics discussed',
  keywords: 'Keywords',
  meeting_type: 'Meeting type',
};

const count = (n: number) => n.toLocaleString('en-US');

/**
 * The explicit summary read on one selected imported Fireflies meeting. The
 * scope is shown before anything is read; the read is local, bounded and never
 * added to Prior context or sent to a cue model.
 */
export function FirefliesSummaryRead({
  view,
  entryKey,
  state,
  canRead,
  onRequest,
  onConfirm,
  onCancel,
  onHide,
  onRefresh,
}: {
  view: CatalogEntryView;
  entryKey: string;
  state: FirefliesSummaryReadState;
  /** False when the host build or version baseline cannot fence a read. */
  canRead: boolean;
  onRequest: () => void;
  onConfirm: () => void;
  onCancel: () => void;
  onHide: () => void;
  onRefresh: () => void;
}) {
  // A read of an older entry revision is not shown once the list reloads newer.
  const current: FirefliesSummaryReadState =
    state.phase !== 'idle' &&
    state.key === entryKey &&
    !(
      state.phase === 'read' &&
      state.result.entryRevision !== view.entry.revision
    )
      ? state
      : { phase: 'idle' };
  const title = view.entry.source.title;
  const hasSummary = (view.metadataComponentKinds ?? []).includes(
    'summaryJson',
  );
  const unavailable = !view.entry.available;

  return (
    <div
      className="ci-summary-read"
      role="region"
      aria-label={`Stored summary for ${title}`}
    >
      {current.phase === 'idle' && (
        <div className="ci-actions">
          <button
            type="button"
            className="secondary-button"
            disabled={
              !canRead ||
              unavailable ||
              (!hasSummary && !view.metadataHasLocalSummary)
            }
            onClick={onRequest}
          >
            Read stored summary…
          </button>
          {!canRead && (
            <span className="ci-meta-line">
              This desktop build cannot read imported summaries.
            </span>
          )}
          {canRead && unavailable && (
            <span className="ci-meta-line">
              Withheld: Fireflies reports this meeting as unavailable.
            </span>
          )}
        </div>
      )}

      {current.phase === 'confirm' && (
        <div className="ci-banner" role="group" aria-label="Before reading">
          <p className="ci-banner-title">
            Read the stored summary of “{title}”?
          </p>
          <ul className="ci-list-bullets">
            <li>
              This meeting only (source rev {view.entry.revision}), from the{' '}
              {view.scopeDisplayLabel} archive that sync already saved on this
              computer.
            </li>
            <li>
              The summary and your local summary edit, if there is one. Not the
              transcript.
            </li>
            <li>
              At most {count(FIREFLIES_SUMMARY_READ_MAX_CHARS)} characters;
              anything longer is cut, and the count below says so.
            </li>
            <li>
              No request to Fireflies. Nothing is added to Prior context or sent
              to a cue model.
            </li>
          </ul>
          <div className="ci-actions">
            <button
              type="button"
              className="primary-button"
              onClick={onConfirm}
            >
              Read summary
            </button>
            <button
              type="button"
              className="secondary-button"
              onClick={onCancel}
            >
              Cancel
            </button>
          </div>
        </div>
      )}

      {current.phase === 'reading' && (
        <div className="ci-banner" role="status">
          <p>Reading the stored summary of “{title}”…</p>
          <div className="ci-actions">
            <button
              type="button"
              className="secondary-button"
              onClick={onCancel}
            >
              Cancel read
            </button>
          </div>
        </div>
      )}

      {current.phase === 'failed' && (
        <div className="ci-banner is-danger" role="alert">
          <p className="ci-banner-title">The summary was not read</p>
          <p>{current.message}</p>
          <div className="ci-actions">
            {current.refresh ? (
              <button
                type="button"
                className="secondary-button"
                onClick={onRefresh}
              >
                Refresh list
              </button>
            ) : (
              <button
                type="button"
                className="secondary-button"
                onClick={onRequest}
              >
                Try again…
              </button>
            )}
            <button type="button" className="text-button" onClick={onHide}>
              Dismiss
            </button>
          </div>
        </div>
      )}

      {current.phase === 'retired' && (
        <div className="ci-banner is-amber" role="status">
          <p className="ci-banner-title">Read stopped · nothing shown</p>
          <p>{current.reason}</p>
          <div className="ci-actions">
            <button
              type="button"
              className="secondary-button"
              disabled={!canRead || unavailable}
              onClick={onRequest}
            >
              Read again…
            </button>
            <button type="button" className="text-button" onClick={onHide}>
              Dismiss
            </button>
          </div>
        </div>
      )}

      {current.phase === 'read' && (
        <div className="ci-summary-read-body">
          {current.result.localSummary !== null && (
            <section aria-label="Your local summary">
              <h5>
                Your local summary (local rev{' '}
                {current.result.localSummaryRevision})
              </h5>
              <p className="ci-component-text">{current.result.localSummary}</p>
            </section>
          )}
          {current.result.sections.length > 0 ? (
            <section aria-label="Fireflies summary">
              <h5>
                Fireflies summary (source rev {current.result.entryRevision})
              </h5>
              {current.result.sections.map((section) => (
                <div key={section.key}>
                  <h6>{SECTION_LABELS[section.key] ?? section.key}</h6>
                  <p className="ci-component-text">{section.text}</p>
                </div>
              ))}
            </section>
          ) : (
            <p className="ci-copy">
              {current.result.providerSummaryStored
                ? 'The stored Fireflies summary has no readable sections.'
                : 'No Fireflies summary is stored for this meeting.'}
            </p>
          )}
          <p className="ci-meta-line" role="status">
            Showing {count(current.result.returnedChars)} of{' '}
            {count(current.result.storedChars)} stored characters
            {current.result.truncated
              ? ` · cut at the ${count(current.result.maxChars)}-character limit`
              : ''}
            . Read from this computer only; not added to Prior context.
          </p>
          <div className="ci-actions">
            <button type="button" className="text-button" onClick={onHide}>
              Hide summary
            </button>
          </div>
        </div>
      )}
    </div>
  );
}
