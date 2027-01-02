import {
  useEffect,
  useId,
  useMemo,
  useRef,
  useState,
  type ReactNode,
} from 'react';
import {
  catalogEntryKey,
  decodeEntryComponents,
  describeCoverageCode,
  describeMeetingDate,
  evaluateRegenerationEligibility,
  filterCatalogEntries,
  formatUtcTimestamp,
  resolveSummaryState,
  type CatalogEntryView,
  type CatalogLibraryFilter,
  type SummaryEditResult,
} from '../lib/integrationCatalog';
import './context-integrations.css';

export interface ContextLibraryProps {
  entries: CatalogEntryView[];
  /** Production listing contains only metadata from one paginated result. */
  metadataPage?: boolean;
  /** False until native catalog IPC & session selection commands are wired. */
  backendActivated: boolean;
  onEditLocalSummary?: (
    view: CatalogEntryView,
    expectedSourceRevision: number,
    expectedLocalSummaryRevision: number,
    nextText: string,
  ) => SummaryEditResult | Promise<SummaryEditResult>;
  onRevertLocalSummary?: (
    view: CatalogEntryView,
    expectedSourceRevision: number,
    expectedLocalSummaryRevision: number,
  ) => SummaryEditResult | Promise<SummaryEditResult>;
  onDeleteLocalEntry?: (view: CatalogEntryView) => void;
  onSelectForSession?: (view: CatalogEntryView) => void;
  /** Explicit stored-summary read for a selected metadata-only entry. */
  renderMetadataSummaryRead?: (
    view: CatalogEntryView,
    key: string,
  ) => ReactNode;
}

const DEFAULT_FILTER: CatalogLibraryFilter = {
  query: '',
  provider: 'all',
  transcript: 'all',
  availability: 'all',
  fromDate: '',
  toDate: '',
  includeUnknownDates: true,
};

function entryKey(view: CatalogEntryView): string {
  return catalogEntryKey(view.scope, view.entry.source.sourceId);
}

/**
 * Isolated Direction C Dated Searchable Context Library.
 * - One canonical meeting row per full scope + sourceId tuple
 *   `(provider, accountId, workspaceId, accessScope, sourceId)` with separate
 *   Full transcript, Summary, Private notes, Speakers & Meeting info components.
 * - Strictly separates source meetingDate/offset/basis from providerCreatedAtMs,
 *   providerUpdatedAtMs, importedAtMs, and fetchedAtMs.
 * - Supports optimistic dual-revision local summary editing & revert while
 *   preserving immutable provider originals and gating transcript regeneration.
 */
export function ContextLibrary({
  entries,
  metadataPage = false,
  backendActivated,
  onEditLocalSummary,
  onRevertLocalSummary,
  onDeleteLocalEntry,
  onSelectForSession,
  renderMetadataSummaryRead,
}: ContextLibraryProps) {
  const id = useId();
  const [filter, setFilter] = useState<CatalogLibraryFilter>(DEFAULT_FILTER);
  const [selectedKey, setSelectedKey] = useState<string | null>(() =>
    entries[0] ? entryKey(entries[0]) : null,
  );
  const [editingSummary, setEditingSummary] = useState(false);
  const [draftSummary, setDraftSummary] = useState('');
  const [editError, setEditError] = useState('');
  const [notice, setNotice] = useState('');
  const [confirmDeleteKey, setConfirmDeleteKey] = useState<string | null>(null);
  const [regenReviewOpen, setRegenReviewOpen] = useState(false);
  const detailHeadingRef = useRef<HTMLHeadingElement>(null);
  const revealDetail = useRef(false);

  const filtered = useMemo(
    () => filterCatalogEntries(entries, filter),
    [entries, filter],
  );

  const unknownDateTotal = useMemo(
    () =>
      entries.filter((item) => !describeMeetingDate(item.entry.source).known)
        .length,
    [entries],
  );

  const selected = useMemo(() => {
    if (!filtered.length) return null;
    return (
      filtered.find((item) => entryKey(item) === selectedKey) ?? filtered[0]
    );
  }, [filtered, selectedKey]);

  const currentSelectedKey = selected ? entryKey(selected) : null;

  // When the list and detail stack (narrow windows), the detail sits under
  // every row, so a chosen meeting is brought into view and focused.
  useEffect(() => {
    if (!revealDetail.current) return;
    revealDetail.current = false;
    const heading = detailHeadingRef.current;
    if (!heading) return;
    const list = heading
      .closest('.ci-lib-grid')
      ?.querySelector('.ci-entry-list');
    const stacked =
      !!list &&
      list.getBoundingClientRect().bottom <=
        heading.getBoundingClientRect().top;
    if (!stacked) return;
    heading.focus({ preventScroll: true });
    heading.scrollIntoView({ block: 'start' });
  }, [currentSelectedKey]);

  // Reset inline draft state only when switching to a different canonical record.
  useEffect(() => {
    setEditingSummary(false);
    setEditError('');
    setConfirmDeleteKey(null);
    setRegenReviewOpen(false);
  }, [currentSelectedKey]);

  const hasActiveFilter =
    filter.query.trim() !== '' ||
    filter.provider !== 'all' ||
    filter.transcript !== 'all' ||
    filter.availability !== 'all' ||
    filter.fromDate !== '' ||
    filter.toDate !== '' ||
    !filter.includeUnknownDates;

  const selectedDecoded = selected ? decodeEntryComponents(selected.entry) : [];
  const selectedMeetingDate = selected
    ? describeMeetingDate(selected.entry.source)
    : null;
  const selectedSummary = selected ? resolveSummaryState(selected.entry) : null;
  const addBlockedReason = !selected
    ? ''
    : !selected.entry.available
      ? 'This meeting is no longer available at the provider, so it cannot be added.'
      : selected.metadataOnly
        ? 'Imported meetings cannot be added to a session yet; only their stored summary can be read here.'
        : !onSelectForSession
          ? 'Adding imported meetings to a session is not available yet.'
          : '';
  const selectedRegen = selected
    ? evaluateRegenerationEligibility(selected.entry)
    : null;

  async function handleSaveSummary() {
    if (!selected || !onEditLocalSummary) return;
    setEditError('');
    setNotice('');
    const result = await onEditLocalSummary(
      selected,
      selected.entry.revision,
      selected.entry.localSummaryRevision,
      draftSummary,
    );
    if (!result.ok) {
      setEditError(result.message);
      return;
    }
    setEditingSummary(false);
    setNotice(
      `Saved local summary (local rev ${result.entry.localSummaryRevision}). Provider original remains untouched; nothing was written back.`,
    );
  }

  async function handleRevertSummary() {
    if (!selected || !onRevertLocalSummary) return;
    setEditError('');
    setNotice('');
    const result = await onRevertLocalSummary(
      selected,
      selected.entry.revision,
      selected.entry.localSummaryRevision,
    );
    if (!result.ok) {
      setEditError(result.message);
      return;
    }
    setEditingSummary(false);
    setNotice(
      `Reverted to provider original summary (local rev ${result.entry.localSummaryRevision}).`,
    );
  }

  return (
    <section
      className="ci-root"
      aria-labelledby={`${id}-title`}
      data-backend-activated={backendActivated ? 'true' : 'false'}
    >
      <div className="ci-section">
        <div className="ci-section-head">
          <div className="ci-heading-row">
            <h2 id={`${id}-title`}>Imported Context Library</h2>
            {!backendActivated && (
              <span className="ci-chip ci-chip-amber">
                <span className="ci-dot" aria-hidden="true" />
                Designed, not built · Fictional contract view
              </span>
            )}
          </div>
          <p className="ci-copy">
            Meetings imported from Granola or Fireflies, stored on this
            computer. Date filters use the meeting date only, never when a
            record was created or imported. Nothing here is sent to a cue model
            unless you add it to a session and approve it.
          </p>
        </div>

        {/* Search & Filter bar */}
        <div
          className="ci-lib-controls"
          role="search"
          aria-label="Search and filter imported context library"
        >
          {metadataPage && (
            <>
              <label htmlFor={`${id}-search`}>Search titles on this page</label>
              <p id={`${id}-search-scope`} className="ci-copy">
                Search and filters apply to this page only and match titles, not
                transcript, summary or note text. Use Previous page or Next page
                to browse more records.
              </p>
            </>
          )}
          <div className="ci-search-row">
            <input
              id={`${id}-search`}
              className="ci-search-input"
              type="search"
              aria-label={
                metadataPage
                  ? undefined
                  : 'Search imported meetings, transcripts, summaries, and notes'
              }
              aria-describedby={metadataPage ? `${id}-search-scope` : undefined}
              placeholder={
                metadataPage
                  ? 'Search titles…'
                  : 'Search titles, transcripts, summaries, and notes…'
              }
              value={filter.query}
              onChange={(event) =>
                setFilter((prev) => ({ ...prev, query: event.target.value }))
              }
            />
            {hasActiveFilter && (
              <button
                type="button"
                className="secondary-button"
                onClick={() => setFilter(DEFAULT_FILTER)}
              >
                Clear filters
              </button>
            )}
          </div>

          <div className="ci-filter-row">
            <div className="ci-filter-field">
              <label htmlFor={`${id}-provider`}>Provider</label>
              <select
                id={`${id}-provider`}
                value={filter.provider}
                onChange={(event) =>
                  setFilter((prev) => ({
                    ...prev,
                    provider: event.target
                      .value as CatalogLibraryFilter['provider'],
                  }))
                }
              >
                <option value="all">All providers</option>
                <option value="granola">Granola</option>
                <option value="fireflies">Fireflies</option>
              </select>
            </div>

            <div className="ci-filter-field">
              <label htmlFor={`${id}-transcript`}>Transcript</label>
              <select
                id={`${id}-transcript`}
                value={filter.transcript}
                onChange={(event) =>
                  setFilter((prev) => ({
                    ...prev,
                    transcript: event.target
                      .value as CatalogLibraryFilter['transcript'],
                  }))
                }
              >
                <option value="all">All transcript states</option>
                <option value="hasTranscript">Has full transcript</option>
                <option value="missingTranscript">
                  Missing / plan-limited transcript
                </option>
                <option value="unconfirmedRetained">
                  Retained component not confirmed
                </option>
              </select>
            </div>

            <div className="ci-filter-field">
              <label htmlFor={`${id}-availability`}>Availability</label>
              <select
                id={`${id}-availability`}
                value={filter.availability}
                onChange={(event) =>
                  setFilter((prev) => ({
                    ...prev,
                    availability: event.target
                      .value as CatalogLibraryFilter['availability'],
                  }))
                }
              >
                <option value="all">All items</option>
                <option value="available">Available</option>
                <option value="unavailable">
                  Unavailable at provider (ineligible)
                </option>
              </select>
            </div>

            <div className="ci-filter-field">
              <label htmlFor={`${id}-from`}>Meeting date from</label>
              <input
                id={`${id}-from`}
                type="date"
                value={filter.fromDate}
                onChange={(event) =>
                  setFilter((prev) => ({
                    ...prev,
                    fromDate: event.target.value,
                  }))
                }
              />
            </div>

            <div className="ci-filter-field">
              <label htmlFor={`${id}-to`}>Meeting date to</label>
              <input
                id={`${id}-to`}
                type="date"
                value={filter.toDate}
                onChange={(event) =>
                  setFilter((prev) => ({ ...prev, toDate: event.target.value }))
                }
              />
            </div>

            <label className="ci-check-label">
              <input
                type="checkbox"
                checked={filter.includeUnknownDates}
                onChange={(event) =>
                  setFilter((prev) => ({
                    ...prev,
                    includeUnknownDates: event.target.checked,
                  }))
                }
              />
              <span>Include unknown meeting dates ({unknownDateTotal})</span>
            </label>
          </div>
        </div>

        <p className="ci-copy" role="status">
          Showing {filtered.length} of {entries.length}{' '}
          {entries.length === 1 ? 'meeting' : 'meetings'}
          {metadataPage ? ' on this page.' : '.'}
        </p>

        {notice && (
          <div className="ci-banner is-amber" role="status">
            <p>{notice}</p>
          </div>
        )}

        {metadataPage && entries.length === 0 ? (
          <div className="ci-banner" role="status">
            <p>
              No meetings are stored for this Fireflies account and date range.
            </p>
          </div>
        ) : filtered.length === 0 ? (
          <div className="ci-banner" role="status">
            <p className="ci-banner-title">
              {metadataPage
                ? 'No meetings on this page match'
                : 'No archived meetings match'}
            </p>
            <p>
              Try clearing your search or date filters. Remember that Fireflies
              records without a verified meeting date only appear when “Include
              unknown meeting dates” is checked.
            </p>
          </div>
        ) : (
          <div className="ci-lib-grid">
            <ul
              className="ci-entry-list"
              aria-label="Canonical imported meetings"
            >
              {filtered.map((item) => {
                const key = entryKey(item);
                const isSelected = key === currentSelectedKey;
                const meetingDate = describeMeetingDate(item.entry.source);
                const decoded = decodeEntryComponents(item.entry);
                const transcript = decoded.find(
                  (c) => c.role === 'transcript' && c.validated,
                );
                const hasMetadataTranscript =
                  !!item.metadataOnly &&
                  (item.metadataComponentKinds ?? []).some(
                    (k) => k === 'transcript' || k === 'transcriptJson',
                  );
                const planLimited = item.entry.source.coverage.includes(
                  'transcriptPlanLimited',
                );
                const unconfirmedRetained = item.entry.source.coverage.includes(
                  'retainedComponentsNotConfirmed',
                );
                const agedOutsideLatestScan =
                  item.providerLastScanAtMs != null &&
                  item.entry.fetchedAtMs < item.providerLastScanAtMs;

                return (
                  <li key={key}>
                    <button
                      type="button"
                      className={`ci-row-button${isSelected ? ' is-selected' : ''}${!item.entry.available ? ' is-unavailable' : ''}`}
                      aria-current={isSelected ? 'true' : undefined}
                      onClick={() => {
                        if (key !== currentSelectedKey)
                          revealDetail.current = true;
                        setSelectedKey(key);
                      }}
                    >
                      <span className="ci-row-title">
                        {item.entry.source.title}
                      </span>

                      <span className="ci-date-line">
                        <span
                          className={
                            meetingDate.known
                              ? 'ci-date-known'
                              : 'ci-date-unknown'
                          }
                        >
                          {meetingDate.known
                            ? `Meeting: ${meetingDate.primaryLabel}${meetingDate.basisLabel ? ` (${meetingDate.basisLabel})` : ''}`
                            : meetingDate.primaryLabel}
                        </span>
                        {item.entry.source.providerCreatedAtMs != null && (
                          <span>
                            {item.provider === 'fireflies'
                              ? 'Transcript created: '
                              : 'Record created: '}
                            {formatUtcTimestamp(
                              item.entry.source.providerCreatedAtMs,
                            )}
                          </span>
                        )}
                      </span>

                      <span className="ci-chip-row">
                        <span className="ci-chip ci-chip-band">
                          {item.scopeDisplayLabel}
                        </span>
                        {transcript ? (
                          <span className="ci-chip ci-chip-amber">
                            Full transcript
                            {transcript.lineCount
                              ? ` · ${transcript.lineCount} lines`
                              : ''}
                          </span>
                        ) : hasMetadataTranscript ? (
                          <span className="ci-chip ci-chip-band">
                            Transcript stored · not readable here
                          </span>
                        ) : planLimited ? (
                          <span className="ci-chip ci-chip-band">
                            No transcript on this plan
                          </span>
                        ) : (
                          <span className="ci-chip">No transcript</span>
                        )}
                        {(item.entry.localSummary ||
                          item.metadataHasLocalSummary) && (
                          <span className="ci-chip ci-chip-amber">
                            Your summary edit
                          </span>
                        )}
                        {unconfirmedRetained && (
                          <span className="ci-chip">
                            Retained not confirmed
                          </span>
                        )}
                        {agedOutsideLatestScan && (
                          <span className="ci-chip">
                            Not in latest scan · Retained
                          </span>
                        )}
                        {!item.entry.available && (
                          <span className="ci-chip ci-chip-danger">
                            Unavailable · Ineligible
                          </span>
                        )}
                      </span>
                    </button>
                  </li>
                );
              })}
            </ul>

            {selected &&
              selectedMeetingDate &&
              selectedSummary &&
              selectedRegen && (
                <article
                  className="ci-detail"
                  aria-label={`Details for ${selected.entry.source.title}`}
                >
                  <div className="ci-provider-head">
                    <div className="ci-provider-title">
                      <h3 ref={detailHeadingRef} tabIndex={-1}>
                        {selected.entry.source.title}
                      </h3>
                      <span className="ci-chip ci-chip-band">
                        {selected.scopeDisplayLabel}
                      </span>
                      <span
                        className={
                          selected.entry.available
                            ? 'ci-chip ci-chip-amber'
                            : 'ci-chip ci-chip-danger'
                        }
                      >
                        {selected.entry.available
                          ? 'Available'
                          : 'Unavailable at provider · Ineligible'}
                      </span>
                    </div>

                    <div className="ci-actions">
                      <button
                        type="button"
                        className="primary-button"
                        disabled={
                          !selected.entry.available ||
                          selected.metadataOnly ||
                          !onSelectForSession
                        }
                        aria-describedby={
                          addBlockedReason ? `${id}-add-reason` : undefined
                        }
                        onClick={() => {
                          onSelectForSession?.(selected);
                          setNotice(
                            `Added bounded snapshot of “${selected.entry.source.title}” to session Prior context. Sending to a cue model still requires Cue processing → Review processing.`,
                          );
                        }}
                      >
                        Add to session Prior context
                      </button>
                      {confirmDeleteKey !== currentSelectedKey && (
                        <button
                          type="button"
                          className="secondary-button ci-danger-button"
                          disabled={
                            selected.metadataOnly || !onDeleteLocalEntry
                          }
                          onClick={() =>
                            setConfirmDeleteKey(currentSelectedKey)
                          }
                        >
                          {selected.metadataOnly
                            ? 'Delete local copy (not available yet)'
                            : 'Delete local copy…'}
                        </button>
                      )}
                    </div>
                  </div>

                  {addBlockedReason && (
                    <p id={`${id}-add-reason`} className="ci-help">
                      {addBlockedReason}
                    </p>
                  )}

                  {selected.metadataOnly && (
                    <div className="ci-banner is-amber" role="status">
                      <p className="ci-banner-title">
                        {renderMetadataSummaryRead
                          ? 'Summary available on request; the transcript, editing and deleting are not available yet'
                          : 'Meeting details only; the full text, editing and deleting are not available yet'}
                      </p>
                      <p>
                        TalkQTE keeps where this meeting came from, its times,
                        and which parts were imported.{' '}
                        {renderMetadataSummaryRead
                          ? 'You can read the stored summary below. Reading the transcript, editing the summary, deleting this meeting and using it in a session are not available yet.'
                          : 'Reading the full text, editing the summary, deleting this meeting and using it in a session are not available yet.'}
                      </p>
                    </div>
                  )}

                  {!selected.entry.available && (
                    <div className="ci-banner is-danger" role="status">
                      <p className="ci-banner-title">
                        Unavailable at provider — withheld from Prior context
                        and cues
                      </p>
                      <p>
                        The provider explicitly reported this meeting no longer
                        accessible. TalkQTE kept your local copy for reference
                        so nothing disappears silently; you can delete it below
                        at any time.
                      </p>
                    </div>
                  )}

                  {confirmDeleteKey === currentSelectedKey && (
                    <div
                      className="ci-banner is-danger"
                      role="group"
                      aria-label={`Confirm deleting local copy of ${selected.entry.source.title}`}
                    >
                      <p className="ci-banner-title">
                        Delete local copy of “{selected.entry.source.title}”?
                      </p>
                      <p>
                        Removes this archived record and its local summary edit
                        from TalkQTE only. Does not modify {selected.provider}.
                      </p>
                      <div className="ci-actions">
                        <button
                          type="button"
                          className="secondary-button ci-danger-button"
                          onClick={() => {
                            onDeleteLocalEntry?.(selected);
                            setConfirmDeleteKey(null);
                            setNotice(
                              `Deleted local copy of “${selected.entry.source.title}”.`,
                            );
                          }}
                        >
                          Delete local copy
                        </button>
                        <button
                          type="button"
                          className="secondary-button"
                          onClick={() => setConfirmDeleteKey(null)}
                        >
                          Keep local copy
                        </button>
                      </div>
                    </div>
                  )}

                  {/* Separated timestamps & provenance */}
                  <dl
                    className="ci-dl"
                    aria-label="Separated timestamps and provenance"
                  >
                    <dt>Meeting date &amp; offset</dt>
                    <dd>
                      <strong>{selectedMeetingDate.primaryLabel}</strong>
                      {selectedMeetingDate.basisLabel && (
                        <>
                          {' '}
                          · Basis: <code>{selectedMeetingDate.basisLabel}</code>
                        </>
                      )}
                    </dd>
                    <dt>
                      {selected.provider === 'fireflies'
                        ? 'Transcript created'
                        : 'Provider created'}
                    </dt>
                    <dd>
                      {formatUtcTimestamp(
                        selected.entry.source.providerCreatedAtMs,
                      )}{' '}
                      (separate from meeting date)
                    </dd>
                    <dt>Cue processing boundary</dt>
                    <dd>
                      <strong>Not approved for cloud cue models.</strong> Adding
                      to session Prior context still requires separate{' '}
                      <em>Cue processing → Review processing</em> approval.
                    </dd>
                  </dl>

                  <details className="settings-more ci-record-details">
                    <summary>Record details</summary>
                    <dl className="ci-dl" aria-label="Record details">
                      <dt>Provider updated</dt>
                      <dd>
                        {formatUtcTimestamp(
                          selected.entry.source.providerUpdatedAtMs,
                        )}
                      </dd>
                      <dt>Local archive times</dt>
                      <dd>
                        Imported{' '}
                        {formatUtcTimestamp(selected.entry.importedAtMs)} · Last
                        observed (this record){' '}
                        <strong>
                          {formatUtcTimestamp(selected.entry.fetchedAtMs)}
                        </strong>
                        {selected.providerLastScanAtMs != null &&
                          selected.entry.fetchedAtMs <
                            selected.providerLastScanAtMs && (
                            <>
                              {' '}
                              — not refreshed or confirmed by latest provider
                              scan (
                              {formatUtcTimestamp(
                                selected.providerLastScanAtMs,
                              )}
                              )
                            </>
                          )}
                      </dd>
                      <dt>Revisions</dt>
                      <dd>
                        Source rev {selected.entry.revision} · Local summary rev{' '}
                        {selected.entry.localSummaryRevision}
                      </dd>
                      {selected.metadataOnly && (
                        <>
                          <dt>Imported parts</dt>
                          <dd>
                            {(selected.metadataComponentKinds ?? []).join(
                              ', ',
                            ) || 'none'}
                          </dd>
                        </>
                      )}
                    </dl>
                    {selected.entry.source.coverage.length > 0 && (
                      <>
                        <p className="ci-banner-title">Coverage notes</p>
                        <ul className="ci-list-bullets">
                          {selected.entry.source.coverage.map((code) => (
                            <li key={code}>{describeCoverageCode(code)}</li>
                          ))}
                        </ul>
                      </>
                    )}
                  </details>

                  {/* Editable Summary & Provider Original section */}
                  <div className="ci-component-box">
                    <div className="ci-provider-head">
                      <h4>
                        Summary{' '}
                        {selected.metadataOnly
                          ? selected.metadataHasLocalSummary
                            ? '(with your edit)'
                            : '(stored on this computer)'
                          : selectedSummary.activeKind === 'localEdited'
                            ? '(Locally edited)'
                            : '(Provider original)'}
                      </h4>
                      <div className="ci-actions">
                        <span
                          className={
                            selected.metadataOnly
                              ? selected.metadataHasLocalSummary
                                ? 'ci-chip ci-chip-amber'
                                : 'ci-chip ci-chip-band'
                              : selectedSummary.activeKind === 'localEdited'
                                ? 'ci-chip ci-chip-amber'
                                : 'ci-chip ci-chip-band'
                          }
                        >
                          {selected.metadataOnly
                            ? selected.metadataHasLocalSummary
                              ? 'Your edit saved'
                              : `From ${selected.provider === 'fireflies' ? 'Fireflies' : 'Granola'}`
                            : selectedSummary.activeKind === 'localEdited'
                              ? `Local rev ${selectedSummary.localSummaryRevision}`
                              : `Provider rev ${selectedSummary.sourceRevision}`}
                        </span>
                      </div>
                    </div>

                    {selected.providerSummaryUpdatedSinceLocalEdit &&
                      selectedSummary.activeKind === 'localEdited' && (
                        <div className="ci-banner is-amber" role="status">
                          <p className="ci-banner-title">
                            Newer provider summary arrived on sync — your local
                            edit was kept
                          </p>
                          <p>
                            Sync never overwrites your local summary overlay.
                            Compare the immutable provider original below or
                            revert whenever you choose.
                          </p>
                        </div>
                      )}

                    {editingSummary ? (
                      <div className="ci-field">
                        <label htmlFor={`${id}-summary-editor`}>
                          Local summary text (stored on this computer only)
                        </label>
                        <textarea
                          id={`${id}-summary-editor`}
                          value={draftSummary}
                          onChange={(event) =>
                            setDraftSummary(event.target.value)
                          }
                        />
                        <span className="ci-help">
                          Saving checks both source rev{' '}
                          {selected.entry.revision} and local rev{' '}
                          {selected.entry.localSummaryRevision}. Never writes
                          back to {selected.provider}.
                        </span>
                        {editError && (
                          <div className="ci-banner is-danger" role="alert">
                            <p>{editError}</p>
                          </div>
                        )}
                        <div className="ci-actions">
                          <button
                            type="button"
                            className="primary-button"
                            onClick={() => void handleSaveSummary()}
                          >
                            Save local summary
                          </button>
                          <button
                            type="button"
                            className="secondary-button"
                            onClick={() => {
                              setEditingSummary(false);
                              setEditError('');
                            }}
                          >
                            Cancel edit
                          </button>
                        </div>
                      </div>
                    ) : (
                      <>
                        <p className="ci-component-text">
                          {selected.metadataOnly
                            ? selected.metadataHasLocalSummary
                              ? renderMetadataSummaryRead
                                ? `A local summary edit (local rev ${selected.entry.localSummaryRevision}) is stored on this computer. Its text is loaded only when you read it.`
                                : `A local summary edit (local rev ${selected.entry.localSummaryRevision}) is stored on this computer, but this version cannot show its text yet.`
                              : (selected.metadataComponentKinds ?? []).some(
                                    (kind) =>
                                      kind === 'summary' ||
                                      kind === 'summaryJson',
                                  )
                                ? renderMetadataSummaryRead
                                  ? 'A provider summary is stored. Its text is loaded only when you read it.'
                                  : 'A summary from the service is stored, but this version cannot show its text yet.'
                                : 'No summary component is recorded in metadata for this entry.'
                            : selectedSummary.activeText ||
                              'No summary stored for this meeting yet.'}
                        </p>
                        {selected.metadataOnly &&
                          renderMetadataSummaryRead?.(
                            selected,
                            currentSelectedKey ?? '',
                          )}
                        {editError && (
                          <div className="ci-banner is-danger" role="alert">
                            <p>{editError}</p>
                          </div>
                        )}
                        <div className="ci-actions">
                          <button
                            type="button"
                            className="secondary-button"
                            disabled={
                              selected.metadataOnly || !onEditLocalSummary
                            }
                            onClick={() => {
                              setEditError('');
                              setDraftSummary(selectedSummary.activeText);
                              setEditingSummary(true);
                            }}
                          >
                            {selected.metadataOnly
                              ? 'Edit local summary (not available yet)'
                              : 'Edit local summary'}
                          </button>
                          {selectedSummary.activeKind === 'localEdited' && (
                            <button
                              type="button"
                              className="secondary-button"
                              disabled={!onRevertLocalSummary}
                              onClick={() => void handleRevertSummary()}
                            >
                              Revert to provider original
                            </button>
                          )}
                        </div>
                      </>
                    )}

                    {selectedSummary.activeKind === 'localEdited' &&
                      selectedSummary.providerOriginalText && (
                        <div className="ci-banner">
                          <p className="ci-banner-title">
                            Provider original summary (preserved · source rev{' '}
                            {selectedSummary.sourceRevision})
                          </p>
                          <p>{selectedSummary.providerOriginalText}</p>
                        </div>
                      )}
                  </div>

                  {/* Transcript-grounded summary regeneration gate */}
                  <div className="ci-component-box">
                    <div className="ci-provider-head">
                      <h4>Regenerate summary from full transcript</h4>
                      <span className="ci-chip ci-chip-amber">
                        Designed, not built
                      </span>
                    </div>
                    {selected.metadataOnly ? (
                      <div className="ci-banner" role="status">
                        <p className="ci-banner-title">
                          Full text is not available yet
                        </p>
                        <p>
                          {(selected.metadataComponentKinds ?? []).some(
                            (k) => k === 'transcript' || k === 'transcriptJson',
                          )
                            ? 'A full transcript is stored on this computer, but this version cannot show it or write new notes from it yet.'
                            : 'No transcript was imported for this meeting, and writing new notes from it is not available yet.'}
                        </p>
                      </div>
                    ) : !selectedRegen.eligible ? (
                      <div className="ci-banner is-danger" role="status">
                        <p className="ci-banner-title">
                          Transcript-grounded regeneration unavailable
                        </p>
                        <p>{selectedRegen.message}</p>
                      </div>
                    ) : (
                      <>
                        <p className="ci-copy">
                          Full transcript available (
                          {selectedRegen.transcriptLineCount}{' '}
                          {selectedRegen.transcriptLineCount === 1
                            ? 'line'
                            : 'lines'}
                          ). Regeneration requires explicit model, scope, and
                          worst-case cost review, outputs verbatim citations,
                          binds to source rev {selected.entry.revision} / local
                          rev {selected.entry.localSummaryRevision} so
                          concurrent edits retire late drafts, and requires
                          review before replacing your local summary.
                        </p>
                        <div className="ci-actions">
                          <button
                            type="button"
                            className="secondary-button"
                            onClick={() => setRegenReviewOpen((open) => !open)}
                          >
                            {regenReviewOpen
                              ? 'Hide regeneration review'
                              : 'Preview regeneration review'}
                          </button>
                        </div>
                        {regenReviewOpen && (
                          <div className="ci-banner is-amber" role="status">
                            <p className="ci-banner-title">
                              Designed, not built — generation endpoint not
                              wired
                            </p>
                            <p>
                              When built, confirming would send only this
                              record’s Full transcript (source rev{' '}
                              {selected.entry.revision}) to your chosen own-key
                              provider, present a cited draft side-by-side
                              before replacing your local summary, and never
                              write back to {selected.provider}.
                            </p>
                          </div>
                        )}
                      </>
                    )}
                  </div>

                  {/* Full decoded source components */}
                  {selectedDecoded.map((component) => (
                    <div key={component.kind} className="ci-component-box">
                      <div className="ci-provider-head">
                        <h4>{component.label}</h4>
                        <div className="ci-actions">
                          <span className="ci-chip ci-chip-band">
                            {component.kind}
                          </span>
                          {component.lineCount != null && (
                            <span className="ci-chip ci-chip-band">
                              {component.lineCount}{' '}
                              {component.lineCount === 1 ? 'line' : 'lines'}
                            </span>
                          )}
                        </div>
                      </div>
                      {component.validated && component.displayText ? (
                        <p className="ci-component-text">
                          {component.displayText}
                        </p>
                      ) : (
                        <div className="ci-banner is-danger" role="status">
                          <p>
                            {component.validationError ??
                              'Component content could not be validated.'}
                          </p>
                        </div>
                      )}
                    </div>
                  ))}
                </article>
              )}
          </div>
        )}
      </div>
    </section>
  );
}
