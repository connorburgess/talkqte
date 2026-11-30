import { useCallback, useEffect, useRef, useState } from 'react';
import {
  UNAVAILABLE_FIREFLIES_HOST_STATUS,
  compareFirefliesVersion,
  extractFirefliesVersion,
  firefliesBodyRead,
  firefliesCatalogList,
  firefliesStatus,
  watchFirefliesHost,
} from '../lib/firefliesHost';
import {
  firefliesListingToEntryViews,
  type CatalogEntryView,
  type CatalogScope,
  type FirefliesCatalogListing,
  type FirefliesHostStatus,
  type FirefliesVersionReceipt,
} from '../lib/integrationCatalog';
import { ContextLibrary } from './ContextLibrary';
import {
  FirefliesSummaryRead,
  type FirefliesSummaryReadState,
} from './FirefliesSummaryRead';
import './context-integrations.css';

const PAGE_SIZE = 25;
const LIFETIME_RELOAD_NOTICE =
  'The Fireflies host restarted or changed. Reload from page 1 to establish a fresh baseline.';

const READ_STOPPED =
  'Fireflies sync was stopped, disconnected or set up again before the summary was read. Read again to see it.';
const READ_CANCELLED = 'You cancelled the read.';
const READ_HOST_CHANGED =
  'The Fireflies host restarted or the meeting changed while reading. Read again to see the current summary.';

function scopeKey(scope: CatalogScope | null | undefined): string {
  return scope
    ? JSON.stringify([
        scope.provider,
        scope.accountId,
        scope.workspaceId,
        scope.accessScope,
      ])
    : '';
}

function errorMessage(error: unknown, fallback: string): string {
  if (error instanceof Error && error.message) return error.message;
  if (typeof error === 'string' && error) return error;
  return fallback;
}

/**
 * Production Meetings → Imported context subview.
 * - Reads metadata-only `fireflies_status()` and `fireflies_catalog_list(scope, offset, limit, snapshot)`.
 * - Preserves exact snapshot pagination across pages and handles stale-snapshot rejection cleanly.
 * - Reads one selected meeting's stored summary only after the person confirms
 *   the shown scope; Stop, Disconnect, setup, a host restart or Cancel retire a
 *   pending read. The text stays in this view: never Prior context or a cue model.
 * - Never enables transcript reads, local summary edit/revert, per-item delete, or cue selection.
 */
export function ImportedContextView({
  onOpenIntegrations,
}: {
  onOpenIntegrations?: () => void;
}) {
  const [hostStatus, setHostStatus] = useState<FirefliesHostStatus>(
    UNAVAILABLE_FIREFLIES_HOST_STATUS,
  );
  const [listing, setListing] = useState<FirefliesCatalogListing | null>(null);
  const [offset, setOffset] = useState(0);
  const [loading, setLoading] = useState(true);
  const [staleNotice, setStaleNotice] = useState('');
  const [error, setError] = useState('');
  const requestSeq = useRef(0);
  const retainedScope = useRef('');
  const pendingRead = useRef(false);
  const versionRef = useRef<FirefliesVersionReceipt | null>(null);
  const [summaryRead, setSummaryRead] = useState<FirefliesSummaryReadState>({
    phase: 'idle',
  });
  const summaryReadToken = useRef(0);
  const pendingSummaryRead = useRef<{
    afterRevision: number;
    key: string;
  } | null>(null);

  /** Retires any pending read; its late reply is discarded by token. */
  const retireSummaryRead = useCallback((reason: string | null) => {
    const pending = pendingSummaryRead.current;
    ++summaryReadToken.current;
    pendingSummaryRead.current = null;
    if (reason === null) setSummaryRead({ phase: 'idle' });
    else if (pending)
      setSummaryRead({ phase: 'retired', key: pending.key, reason });
  }, []);

  const startSummaryRead = useCallback(
    async (view: CatalogEntryView, key: string) => {
      const version = versionRef.current;
      if (!version) return;
      const token = ++summaryReadToken.current;
      pendingSummaryRead.current = { afterRevision: version.revision, key };
      setSummaryRead({ phase: 'reading', key });
      try {
        const result = await firefliesBodyRead({
          lifetime: version.lifetime,
          afterRevision: version.revision,
          scope: view.scope,
          sourceId: view.entry.source.sourceId,
          entryRevision: view.entry.revision,
          part: 'summary',
        });
        if (token !== summaryReadToken.current) return;
        pendingSummaryRead.current = null;
        if (
          result.lifetime !== versionRef.current?.lifetime ||
          result.sourceId !== view.entry.source.sourceId ||
          result.entryRevision !== view.entry.revision
        ) {
          setSummaryRead({ phase: 'retired', key, reason: READ_HOST_CHANGED });
          return;
        }
        setSummaryRead({ phase: 'read', key, result });
      } catch (err) {
        if (token !== summaryReadToken.current) return;
        pendingSummaryRead.current = null;
        const message = errorMessage(
          err,
          'The stored summary could not be read.',
        );
        if (/operation was stopped/i.test(message)) {
          setSummaryRead({ phase: 'retired', key, reason: READ_STOPPED });
          return;
        }
        setSummaryRead({
          phase: 'failed',
          key,
          message,
          refresh: /archive changed|no longer in the local|scope changed/i.test(
            message,
          ),
        });
      }
    },
    [],
  );

  const loadPage = useCallback(
    async (
      scope: CatalogScope,
      nextOffset: number,
      snapshot: number | null,
    ) => {
      const seq = ++requestSeq.current;
      pendingRead.current = true;
      setLoading(true);
      setError('');
      try {
        const next = await firefliesCatalogList(
          scope,
          nextOffset,
          PAGE_SIZE,
          snapshot,
        );
        if (seq !== requestSeq.current) return;
        const incoming = extractFirefliesVersion(next);
        const order = compareFirefliesVersion(versionRef.current, incoming);
        if (order === 'stale') return;
        if (order === 'lifetime-changed') {
          retireSummaryRead(null);
          setListing(null);
          setOffset(0);
          setStaleNotice(LIFETIME_RELOAD_NOTICE);
          return;
        }
        if (incoming) versionRef.current = incoming;
        if (scopeKey(next.scope) !== scopeKey(scope)) {
          throw new Error('The archive changed. Restart the listing.');
        }
        setListing(next);
        setOffset(nextOffset);
        setStaleNotice('');
      } catch (err) {
        if (seq !== requestSeq.current) return;
        const msg = errorMessage(err, 'Could not load imported context.');
        if (/archive changed|restart the listing|stale/i.test(msg)) {
          setStaleNotice(
            'The local Fireflies archive changed while browsing pages. Reload from page 1 to view a consistent snapshot.',
          );
        } else {
          setError(msg);
        }
      } finally {
        if (seq === requestSeq.current) {
          pendingRead.current = false;
          setLoading(false);
        }
      }
    },
    [retireSummaryRead],
  );

  const refreshFromPageOne = useCallback(async () => {
    const seq = ++requestSeq.current;
    pendingRead.current = true;
    setLoading(true);
    setError('');
    try {
      const nextStatus = await firefliesStatus();
      if (seq !== requestSeq.current) return;
      const incoming = extractFirefliesVersion(nextStatus);
      const order = compareFirefliesVersion(versionRef.current, incoming);
      if (order === 'stale') {
        pendingRead.current = false;
        setLoading(false);
        return;
      }
      if (incoming) versionRef.current = incoming;
      if (
        order === 'lifetime-changed' ||
        retainedScope.current !== scopeKey(nextStatus.scope)
      ) {
        retireSummaryRead(null);
        setListing(null);
        setOffset(0);
      }
      retainedScope.current = scopeKey(nextStatus.scope);
      setHostStatus(nextStatus);
      if (nextStatus.scope) {
        await loadPage(nextStatus.scope, 0, null);
      } else {
        setListing(null);
        setOffset(0);
        setStaleNotice('');
        pendingRead.current = false;
        setLoading(false);
      }
    } catch (err) {
      if (seq !== requestSeq.current) return;
      pendingRead.current = false;
      setError(errorMessage(err, 'Imported context status is unavailable.'));
      setLoading(false);
    }
  }, [loadPage, retireSummaryRead]);

  useEffect(() => {
    let alive = true;
    let stopWatch: (() => void) | undefined;

    // Subscribe before reading so changes during the first read retire it too.
    void watchFirefliesHost(
      (next) => {
        if (!alive) return;
        const incoming = extractFirefliesVersion(next);
        const order = compareFirefliesVersion(versionRef.current, incoming);
        if (order === 'stale') return;
        if (order === 'lifetime-changed') {
          retireSummaryRead(null);
          ++requestSeq.current;
          pendingRead.current = false;
          setLoading(false);
          setError('');
          setListing(null);
          setOffset(0);
          setStaleNotice(LIFETIME_RELOAD_NOTICE);
          return;
        }
        if (incoming) versionRef.current = incoming;
        const changedScope = retainedScope.current !== scopeKey(next.scope);
        const pendingSummary = pendingSummaryRead.current;
        if (changedScope || !next.scope) retireSummaryRead(null);
        else if (
          pendingSummary &&
          (next.bodyReadFence ?? 0) > pendingSummary.afterRevision
        ) {
          retireSummaryRead(READ_STOPPED);
        }
        const interruptedRead = pendingRead.current;
        ++requestSeq.current;
        pendingRead.current = false;
        retainedScope.current = scopeKey(next.scope);
        setHostStatus(next);
        setLoading(false);
        setError('');
        if (changedScope || !next.scope) {
          setListing(null);
          setOffset(0);
        }
        if (!next.scope) setStaleNotice('');
        else if (changedScope || interruptedRead) {
          setStaleNotice(
            'The local Fireflies archive updated. Reload from page 1 to view the latest snapshot.',
          );
        }
      },
      (receipt) => {
        if (!alive) return;
        const order = compareFirefliesVersion(versionRef.current, receipt);
        if (order === 'stale') return;
        if (order === 'lifetime-changed') {
          retireSummaryRead(null);
          ++requestSeq.current;
          pendingRead.current = false;
          setLoading(false);
          setError('');
          setListing(null);
          setOffset(0);
          setStaleNotice(LIFETIME_RELOAD_NOTICE);
          return;
        }
        if (receipt) versionRef.current = receipt;
        ++requestSeq.current;
        pendingRead.current = false;
        setLoading(false);
        setError('');
        setStaleNotice(
          'The local Fireflies archive updated. Reload from page 1 to view the latest snapshot.',
        );
      },
    )
      .then((unlisten) => {
        if (alive) {
          stopWatch = unlisten;
          void refreshFromPageOne();
        } else unlisten();
      })
      .catch(() => {
        if (!alive) return;
        setError(
          'Imported context updates are unavailable. Reopen this view to try again.',
        );
        setLoading(false);
      });

    return () => {
      alive = false;
      ++requestSeq.current;
      ++summaryReadToken.current;
      pendingRead.current = false;
      pendingSummaryRead.current = null;
      stopWatch?.();
    };
  }, [refreshFromPageOne, retireSummaryRead]);

  const scope = listing?.scope ?? hostStatus.scope ?? null;
  const entries = listing ? firefliesListingToEntryViews(listing) : [];
  const total = listing?.total ?? 0;
  const hasPrev = offset > 0;
  const hasNext = listing !== null && offset + entries.length < total;
  const currentPage = Math.floor(offset / PAGE_SIZE) + 1;
  const totalPages = Math.max(1, Math.ceil(total / PAGE_SIZE));
  const canReadSummary =
    typeof hostStatus.bodyReadFence === 'number' &&
    extractFirefliesVersion(listing) !== null;

  return (
    <div className="ci-root" aria-busy={loading}>
      <h1 className="ci-page-title">Imported context</h1>
      {staleNotice && (
        <div className="ci-banner is-amber" role="status">
          <p className="ci-banner-title">Archive snapshot updated</p>
          <p>{staleNotice}</p>
          <div className="ci-actions">
            <button
              type="button"
              className="secondary-button"
              disabled={loading}
              onClick={() => void refreshFromPageOne()}
            >
              Reload from page 1
            </button>
          </div>
        </div>
      )}

      {error && (
        <div className="ci-banner is-danger" role="alert">
          <p>{error}</p>
        </div>
      )}

      {!scope ? (
        <section className="ci-section" aria-label="Imported context archive">
          <div className="ci-section-head">
            <div className="ci-heading-row">
              <h2>Imported Context Library</h2>
              {!hostStatus.backendActivated && (
                <span className="ci-chip ci-chip-amber">
                  <span className="ci-dot" aria-hidden="true" />
                  Desktop host unavailable
                </span>
              )}
            </div>
            <p className="ci-copy">
              No imported Fireflies or Granola archive is retained on this
              computer yet. Granola continual archive sync remains unactivated
              pending verified workspace binding; Fireflies setup lives in
              Settings → Integrations.
            </p>
          </div>
          {onOpenIntegrations && (
            <div className="ci-actions">
              <button
                type="button"
                className="secondary-button"
                onClick={onOpenIntegrations}
              >
                Open Settings → Integrations
              </button>
            </div>
          )}
        </section>
      ) : (
        <>
          {listing ? (
            <ContextLibrary
              entries={entries}
              metadataPage
              backendActivated={hostStatus.backendActivated}
              renderMetadataSummaryRead={(view, key) =>
                view.provider === 'fireflies' ? (
                  <FirefliesSummaryRead
                    view={view}
                    entryKey={key}
                    state={summaryRead}
                    canRead={canReadSummary}
                    onRequest={() => {
                      retireSummaryRead(null);
                      setSummaryRead({ phase: 'confirm', key });
                    }}
                    onConfirm={() => void startSummaryRead(view, key)}
                    onCancel={() => {
                      if (pendingSummaryRead.current) {
                        retireSummaryRead(READ_CANCELLED);
                      } else retireSummaryRead(null);
                    }}
                    onHide={() => retireSummaryRead(null)}
                    onRefresh={() => {
                      retireSummaryRead(null);
                      void refreshFromPageOne();
                    }}
                  />
                ) : null
              }
            />
          ) : loading ? (
            <p className="ci-copy" role="status">
              Loading imported context…
            </p>
          ) : null}

          <div
            className="ci-provider-head"
            role="navigation"
            aria-label="Imported context pagination"
          >
            {listing && (
              <span className="ci-meta-line">
                <span>
                  Page <strong>{currentPage}</strong> of{' '}
                  <strong>{totalPages}</strong>
                </span>
                <span>
                  Total retained in scope: <strong>{total}</strong>
                </span>
                {listing && (
                  <span>
                    Snapshot: <strong>#{listing.snapshot}</strong>
                  </span>
                )}
              </span>
            )}
            <div className="ci-actions">
              <button
                type="button"
                className="secondary-button"
                disabled={loading || !hasPrev || !listing}
                onClick={() => {
                  if (!listing) return;
                  void loadPage(
                    listing.scope,
                    Math.max(0, offset - PAGE_SIZE),
                    listing.snapshot,
                  );
                }}
              >
                Previous page
              </button>
              <button
                type="button"
                className="secondary-button"
                disabled={loading || !hasNext || !listing}
                onClick={() => {
                  if (!listing) return;
                  void loadPage(
                    listing.scope,
                    offset + PAGE_SIZE,
                    listing.snapshot,
                  );
                }}
              >
                Next page
              </button>
              <button
                type="button"
                className="text-button"
                disabled={loading}
                onClick={() => void refreshFromPageOne()}
              >
                Refresh list
              </button>
            </div>
          </div>
        </>
      )}
    </div>
  );
}
