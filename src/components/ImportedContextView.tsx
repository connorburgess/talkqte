import { useCallback, useEffect, useRef, useState } from 'react';
import {
  UNAVAILABLE_FIREFLIES_HOST_STATUS,
  firefliesCatalogList,
  firefliesStatus,
  watchFirefliesHost,
} from '../lib/firefliesHost';
import {
  firefliesListingToEntryViews,
  type CatalogScope,
  type FirefliesCatalogListing,
  type FirefliesHostStatus,
} from '../lib/integrationCatalog';
import { ContextLibrary } from './ContextLibrary';
import './context-integrations.css';

const PAGE_SIZE = 25;

function errorMessage(error: unknown, fallback: string): string {
  if (error instanceof Error && error.message) return error.message;
  if (typeof error === 'string' && error) return error;
  return fallback;
}

/**
 * Production Meetings → Imported context subview.
 * - Reads metadata-only `fireflies_status()` and `fireflies_catalog_list(scope, offset, limit, snapshot)`.
 * - Preserves exact snapshot pagination across pages and handles stale-snapshot rejection cleanly.
 * - Never enables unbuilt body reads, local summary edit/revert, per-item delete, or cue selection.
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

  const loadPage = useCallback(
    async (
      scope: CatalogScope,
      nextOffset: number,
      snapshot: number | null,
    ) => {
      const seq = ++requestSeq.current;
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
        if (seq === requestSeq.current) setLoading(false);
      }
    },
    [],
  );

  const refreshFromPageOne = useCallback(async () => {
    const seq = ++requestSeq.current;
    setLoading(true);
    setError('');
    try {
      const nextStatus = await firefliesStatus();
      if (seq !== requestSeq.current) return;
      setHostStatus(nextStatus);
      if (nextStatus.scope) {
        await loadPage(nextStatus.scope, 0, null);
      } else {
        setListing(null);
        setOffset(0);
        setStaleNotice('');
        setLoading(false);
      }
    } catch (err) {
      if (seq !== requestSeq.current) return;
      setError(errorMessage(err, 'Imported context status is unavailable.'));
      setLoading(false);
    }
  }, [loadPage]);

  useEffect(() => {
    let alive = true;
    let stopWatch: (() => void) | undefined;

    void refreshFromPageOne();

    void watchFirefliesHost(
      (next) => {
        if (!alive) return;
        setHostStatus(next);
        if (!next.scope) {
          setListing(null);
          setOffset(0);
        }
      },
      () => {
        if (!alive) return;
        setStaleNotice(
          'The local Fireflies archive updated. Reload from page 1 to view the latest snapshot.',
        );
      },
    ).then((unlisten) => {
      if (alive) stopWatch = unlisten;
      else unlisten();
    });

    return () => {
      alive = false;
      stopWatch?.();
    };
  }, [refreshFromPageOne]);

  const scope = listing?.scope ?? hostStatus.scope ?? null;
  const entries = listing ? firefliesListingToEntryViews(listing) : [];
  const total = listing?.total ?? 0;
  const hasPrev = offset > 0;
  const hasNext = listing !== null && offset + entries.length < total;
  const currentPage = Math.floor(offset / PAGE_SIZE) + 1;
  const totalPages = Math.max(1, Math.ceil(total / PAGE_SIZE));

  return (
    <div className="ci-root">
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
          <ContextLibrary
            entries={entries}
            metadataPage
            backendActivated={hostStatus.backendActivated}
          />

          <div
            className="ci-provider-head"
            role="navigation"
            aria-label="Imported context pagination"
          >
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
