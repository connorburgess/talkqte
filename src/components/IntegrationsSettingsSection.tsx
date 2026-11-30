import { useCallback, useEffect, useRef, useState } from 'react';
import {
  GRANOLA_UNACTIVATED_SNAPSHOT,
  UNAVAILABLE_FIREFLIES_HOST_STATUS,
  compareFirefliesVersion,
  extractFirefliesVersion,
  firefliesConnect,
  firefliesDeleteLocalArchive,
  firefliesDisconnect,
  firefliesPauseSync,
  firefliesSetAutoSync,
  firefliesStatus,
  firefliesSyncNow,
  watchFirefliesHost,
} from '../lib/firefliesHost';
import {
  firefliesHostStatusToProviderSnapshot,
  type FirefliesDateWindow,
  type FirefliesHostStatus,
  type FirefliesSelection,
  type FirefliesVersionReceipt,
  type ProviderId,
} from '../lib/integrationCatalog';
import { ContextIntegrations } from './ContextIntegrations';

function errorMessage(error: unknown, fallback: string): string {
  if (error instanceof Error && error.message) return error.message;
  if (typeof error === 'string' && error) return error;
  return fallback;
}

/**
 * Production Settings → Integrations mount.
 * - Subscribes to host events before reading initial metadata-only `fireflies_status()`
 *   (zero credential reads, zero network).
 * - Enforces per-controller lifetime and monotonic revision ordering across startup reads,
 *   command replies, and events, with independent action ownership so older completions
 *   cannot clear a newer operation's busy state or overwrite a newer error/status.
 * - Wires the implemented Fireflies setup/sync commands and the confirmed
 *   local-archive deletion;
 *   Granola continual sync stays explicitly disabled (workspace binding unverified).
 * - Keeps unbuilt detail/edit/per-meeting delete/regeneration controls visibly unavailable.
 */
export function IntegrationsSettingsSection({
  onOpenImportedContext,
}: {
  onOpenImportedContext?: () => void;
}) {
  const [ffStatus, setFfStatus] = useState<FirefliesHostStatus>(
    UNAVAILABLE_FIREFLIES_HOST_STATUS,
  );
  const [busyProvider, setBusyProvider] = useState<ProviderId | null>(null);
  const [actionError, setActionError] = useState('');
  const aliveRef = useRef(true);
  const versionRef = useRef<FirefliesVersionReceipt | null>(null);
  const actionSeqRef = useRef(0);
  const baselineSeqRef = useRef(0);

  const applyStatus = useCallback(
    (
      next: FirefliesHostStatus,
      options: { allowNewLifetime: boolean; onLifetimeChanged?: () => void },
    ) => {
      if (!aliveRef.current) return false;
      const incoming = extractFirefliesVersion(next);
      const order = compareFirefliesVersion(versionRef.current, incoming);
      if (order === 'stale') return false;
      if (order === 'lifetime-changed' && !options.allowNewLifetime) {
        options.onLifetimeChanged?.();
        return false;
      }
      if (incoming) versionRef.current = incoming;
      setFfStatus(next);
      return true;
    },
    [],
  );

  const reloadBaseline = useCallback(() => {
    const seq = ++baselineSeqRef.current;
    firefliesStatus()
      .then((next) => {
        if (!aliveRef.current || seq !== baselineSeqRef.current) return;
        applyStatus(next, { allowNewLifetime: true });
      })
      .catch(() => {
        if (!aliveRef.current || seq !== baselineSeqRef.current) return;
        if (!versionRef.current) setFfStatus(UNAVAILABLE_FIREFLIES_HOST_STATUS);
      });
  }, [applyStatus]);

  useEffect(() => {
    aliveRef.current = true;
    let stopWatch: (() => void) | undefined;

    // Subscribe before reading initial status so events during startup are never missed
    // and out-of-order deliveries are ordered by host lifetime + revision.
    void watchFirefliesHost((next) => {
      if (!aliveRef.current) return;
      const applied = applyStatus(next, {
        allowNewLifetime: false,
        onLifetimeChanged: reloadBaseline,
      });
      if (applied) {
        // Retire any in-flight baseline read older than this accepted event.
        ++baselineSeqRef.current;
      }
    })
      .then((unlisten) => {
        if (aliveRef.current) {
          stopWatch = unlisten;
          reloadBaseline();
        } else {
          unlisten();
        }
      })
      .catch(() => {
        if (!aliveRef.current) return;
        reloadBaseline();
      });

    return () => {
      aliveRef.current = false;
      ++baselineSeqRef.current;
      ++actionSeqRef.current;
      stopWatch?.();
    };
  }, [applyStatus, reloadBaseline]);

  const runFireflies = useCallback(
    async (
      work: () => Promise<FirefliesHostStatus>,
      fallbackError: string,
    ): Promise<boolean> => {
      const seq = ++actionSeqRef.current;
      setBusyProvider('fireflies');
      setActionError('');
      try {
        const next = await work();
        if (!aliveRef.current) return false;
        applyStatus(next, {
          allowNewLifetime: false,
          onLifetimeChanged: reloadBaseline,
        });
        return true;
      } catch (error) {
        if (!aliveRef.current) return false;
        if (seq === actionSeqRef.current) {
          setActionError(errorMessage(error, fallbackError));
        }
        // Re-read metadata-only status so UI reflects host truth after refusal
        // without allowing a stale reply to roll back a newer revision.
        firefliesStatus()
          .then((next) => {
            if (!aliveRef.current) return;
            applyStatus(next, {
              allowNewLifetime: false,
              onLifetimeChanged: reloadBaseline,
            });
          })
          .catch(() => {});
        return false;
      } finally {
        if (aliveRef.current && seq === actionSeqRef.current) {
          setBusyProvider(null);
        }
      }
    },
    [applyStatus, reloadBaseline],
  );

  const providers = [
    GRANOLA_UNACTIVATED_SNAPSHOT,
    firefliesHostStatusToProviderSnapshot(ffStatus),
  ];

  return (
    <ContextIntegrations
      providers={providers}
      backendActivated={false}
      busyProvider={busyProvider}
      actionError={actionError}
      onConnectFireflies={(
        apiKey: string | null,
        selection: FirefliesSelection,
        dateWindow: FirefliesDateWindow,
      ) =>
        runFireflies(
          () => firefliesConnect(apiKey, selection, dateWindow),
          'Could not connect Fireflies.',
        ).then(() => undefined)
      }
      onToggleAutoSync={(provider, enabled) => {
        if (provider !== 'fireflies') return;
        void runFireflies(
          () => firefliesSetAutoSync(enabled),
          'Could not update Fireflies continual sync.',
        );
      }}
      onSyncNow={(provider) => {
        if (provider !== 'fireflies') return;
        void runFireflies(
          () => firefliesSyncNow(),
          'Could not start Fireflies scan.',
        );
      }}
      onPauseSync={(provider) => {
        if (provider !== 'fireflies') return;
        void runFireflies(
          () => firefliesPauseSync(),
          'Could not pause Fireflies sync.',
        );
      }}
      onDisconnect={(provider) => {
        if (provider !== 'fireflies') return;
        void runFireflies(
          () => firefliesDisconnect(),
          'Could not disconnect Fireflies.',
        );
      }}
      onDeleteLocalArchive={(provider) => {
        if (provider !== 'fireflies') return false;
        return runFireflies(
          () => firefliesDeleteLocalArchive(),
          'Could not delete the local Fireflies archive.',
        );
      }}
      onOpenImportedContext={onOpenImportedContext}
    />
  );
}
