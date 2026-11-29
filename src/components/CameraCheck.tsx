import { useCallback, useEffect, useId, useRef, useState } from 'react';
import { Camera, CameraOff } from 'lucide-react';
import { desktop } from '../lib/bridge';
import { platformName, usePlatform } from '../lib/platform';
import {
  CAMERA_FRAME_PULL_INTERVAL_MS,
  CAMERA_HEARTBEAT_INTERVAL_MS,
  cameraStateLabel,
  nextCameraRequestId,
  openCameraPrivacySettings,
  pullCameraCheckFrame,
  readCameraCheckSnapshot,
  selectCameraDevice,
  sendCameraCheckHeartbeat,
  shouldAcceptCameraFrame,
  shouldAcceptCameraSnapshot,
  startCameraCheck,
  stopCameraCheck,
  UNAVAILABLE_CAMERA_CHECK_SNAPSHOT,
  watchCameraCheckStatus,
  type CameraCheckCursor,
  type CameraCheckFrame,
  type CameraCheckIdentity,
  type CameraCheckSnapshot,
} from '../lib/cameraCheck';
import './camera-check.css';

const MAX_RETIRED_IDENTITIES = 32;

function errorMessage(err: unknown, fallback: string): string {
  if (typeof err === 'string' && err.trim()) return err;
  if (err instanceof Error && err.message.trim()) return err.message;
  return fallback;
}

function isDocumentVisible(): boolean {
  return (
    typeof document === 'undefined' || document.visibilityState === 'visible'
  );
}

function rememberBounded(set: Set<string>, value: string | null): boolean {
  if (!value || set.has(value)) return false;
  if (set.size >= MAX_RETIRED_IDENTITIES) {
    const oldest = set.values().next().value;
    if (oldest !== undefined) set.delete(oldest);
  }
  set.add(value);
  return true;
}

/** Collects independent scoped stop targets for the current native preview
 * and any distinct in-flight start/switch request nonce. Never mixes an older
 * snapshot's `previewId` with a newer pending `requestId`. */
function collectStopIdentities(
  snapshot: CameraCheckSnapshot,
  pendingRequestId: string | null,
): CameraCheckIdentity[] {
  const targets: CameraCheckIdentity[] = [];
  if (
    (snapshot.state === 'starting' || snapshot.state === 'previewing') &&
    (snapshot.previewId || snapshot.requestId)
  ) {
    targets.push({
      previewId: snapshot.previewId,
      requestId: snapshot.requestId,
    });
  }
  if (pendingRequestId && pendingRequestId !== snapshot.requestId) {
    targets.push({ requestId: pendingRequestId });
  }
  return targets;
}

/** Optional pre-call local camera check in Settings → Capture & prompts.
 *
 * - Passive in-memory read only on mount (zero hardware enumeration or OS
 *   camera permission request until the person explicitly presses Check camera).
 * - Gates loops, frame acceptance, heartbeats, and starts on BOTH the explicit
 *   `visible` prop (guarding Settings `hidden={...}` sections) AND reactive
 *   `document.visibilityState` / `pagehide` plus a monotonic visibility epoch.
 * - Retires hidden preview identities (`previewId` / `requestId`) on the UI
 *   side so if a hidden Stop fails, reopening the document or Settings tab
 *   never resumes frame pulls or renews heartbeats for that retired identity
 *   while still displaying native's honest unconfirmed state (never faking Off).
 * - Cancels the active preview and any distinct pending start/switch request
 *   nonce separately so held switches never mix old `previewId` with a new
 *   `requestId` and never resurrect or stop a later preview.
 * - Displays `Stopping…` strictly from native confirmation (`state === 'stopping'`),
 *   never inferred from a button click. */
export function CameraCheck({ visible }: { visible: boolean }) {
  const id = useId();
  const platform = usePlatform();
  const [docVisible, setDocVisible] = useState(isDocumentVisible);
  const [snapshot, setSnapshot] = useState<CameraCheckSnapshot>(
    UNAVAILABLE_CAMERA_CHECK_SNAPSHOT,
  );
  const [backendRegistered, setBackendRegistered] = useState(false);
  const [frame, setFrame] = useState<CameraCheckFrame | null>(null);
  const [preferredDeviceId, setPreferredDeviceId] = useState<string | null>(
    null,
  );
  const [actionError, setActionError] = useState('');
  const [pendingAction, setPendingAction] = useState<
    'start' | 'switch' | 'stop' | null
  >(null);
  const [retiredVersion, setRetiredVersion] = useState(0);

  const effectiveVisible = visible && docVisible;
  const visiblePropRef = useRef(visible);
  const effectiveVisibleRef = useRef(effectiveVisible);
  const mountedRef = useRef(true);
  const backendRegisteredRef = useRef(false);
  const snapshotRef = useRef<CameraCheckSnapshot>(
    UNAVAILABLE_CAMERA_CHECK_SNAPSHOT,
  );
  const cursorRef = useRef<CameraCheckCursor>({
    controllerId: null,
    revision: 0,
  });
  const retiredPreviewIdsRef = useRef<Set<string>>(new Set());
  const retiredRequestIdsRef = useRef<Set<string>>(new Set());
  const lastFrameSeqRef = useRef(0);
  const visibilityEpochRef = useRef(0);
  const requestSeqRef = useRef(0);
  const pendingRequestIdRef = useRef<string | null>(null);
  const focusStartAfterStopRef = useRef(false);
  const startBtnRef = useRef<HTMLButtonElement>(null);
  const stopBtnRef = useRef<HTMLButtonElement>(null);

  const isSnapshotRetired = useCallback(
    (snap: CameraCheckSnapshot): boolean => {
      if (snap.state !== 'starting' && snap.state !== 'previewing')
        return false;
      return (
        (snap.previewId !== null &&
          retiredPreviewIdsRef.current.has(snap.previewId)) ||
        (snap.requestId !== null &&
          retiredRequestIdsRef.current.has(snap.requestId))
      );
    },
    [],
  );

  const markIdentitiesRetired = useCallback(
    (snap: CameraCheckSnapshot, pendingRequestId: string | null) => {
      let changed = false;
      if (snap.state === 'starting' || snap.state === 'previewing') {
        if (rememberBounded(retiredPreviewIdsRef.current, snap.previewId)) {
          changed = true;
        }
        if (rememberBounded(retiredRequestIdsRef.current, snap.requestId)) {
          changed = true;
        }
      }
      if (rememberBounded(retiredRequestIdsRef.current, pendingRequestId)) {
        changed = true;
      }
      if (changed) {
        setRetiredVersion((v) => v + 1);
      }
    },
    [],
  );

  const clearFrame = useCallback(() => {
    lastFrameSeqRef.current = 0;
    setFrame(null);
  }, []);

  const applySnapshot = useCallback(
    (next: CameraCheckSnapshot): boolean => {
      if (!mountedRef.current) return false;
      if (!shouldAcceptCameraSnapshot(cursorRef.current, next)) return false;

      const prevState = snapshotRef.current.state;
      const prevPreviewId = snapshotRef.current.previewId;
      cursorRef.current = {
        controllerId: next.controllerId,
        revision: next.revision,
      };
      snapshotRef.current = next;
      setSnapshot(next);

      if (next.selectedDeviceId) {
        setPreferredDeviceId(next.selectedDeviceId);
      } else if (next.devices.length === 0) {
        setPreferredDeviceId(null);
      }

      if (
        !effectiveVisibleRef.current ||
        next.state !== 'previewing' ||
        next.previewId !== prevPreviewId ||
        isSnapshotRetired(next)
      ) {
        clearFrame();
      }

      if (
        next.state !== 'starting' &&
        next.requestId === pendingRequestIdRef.current
      ) {
        pendingRequestIdRef.current = null;
      }

      // When a user-initiated stop transitions to confirmed `off`, return focus
      // cleanly to Check camera if the pane is still visibly open.
      if (
        focusStartAfterStopRef.current &&
        next.state === 'off' &&
        prevState !== 'off'
      ) {
        focusStartAfterStopRef.current = false;
        if (effectiveVisibleRef.current) {
          requestAnimationFrame(() => startBtnRef.current?.focus());
        }
      } else if (next.state === 'previewing') {
        focusStartAfterStopRef.current = false;
      }

      return true;
    },
    [clearFrame, isSnapshotRetired],
  );

  const sendScopedStops = useCallback(
    (targets: CameraCheckIdentity[], reason: 'user' | 'hidden'): void => {
      clearFrame();
      if (!backendRegisteredRef.current || targets.length === 0) return;

      const seq = ++requestSeqRef.current;
      if (reason === 'user') {
        setPendingAction('stop');
        setActionError('');
        focusStartAfterStopRef.current = true;
      }

      void Promise.allSettled(targets.map((target) => stopCameraCheck(target)))
        .then((results) => {
          if (!mountedRef.current) return;
          let latestOff = false;
          let firstRejection: unknown = null;
          let anyFulfilled = false;
          for (const result of results) {
            if (result.status === 'fulfilled') {
              anyFulfilled = true;
              applySnapshot(result.value);
              if (result.value.state === 'off') latestOff = true;
            } else if (firstRejection === null) {
              firstRejection = result.reason;
            }
          }
          if (reason === 'user') {
            if (anyFulfilled && latestOff && effectiveVisibleRef.current) {
              focusStartAfterStopRef.current = false;
              requestAnimationFrame(() => startBtnRef.current?.focus());
            } else if (!anyFulfilled && firstRejection !== null) {
              focusStartAfterStopRef.current = false;
              setActionError(
                errorMessage(
                  firstRejection,
                  'Could not stop the camera preview. Try again.',
                ),
              );
            }
          }
        })
        .finally(() => {
          if (mountedRef.current && requestSeqRef.current === seq) {
            setPendingAction(null);
          }
        });
    },
    [applySnapshot, clearFrame],
  );

  const retireForHidden = useCallback(() => {
    effectiveVisibleRef.current = false;
    visibilityEpochRef.current += 1;
    focusStartAfterStopRef.current = false;
    clearFrame();
    markIdentitiesRetired(snapshotRef.current, pendingRequestIdRef.current);
    const targets = collectStopIdentities(
      snapshotRef.current,
      pendingRequestIdRef.current,
    );
    pendingRequestIdRef.current = null;
    if (targets.length > 0) {
      sendScopedStops(targets, 'hidden');
    }
  }, [clearFrame, markIdentitiesRetired, sendScopedStops]);

  // Passive mount read + main-window-only status listener (zero enumeration).
  useEffect(() => {
    mountedRef.current = true;
    let disposed = false;
    let stopStatusWatch: (() => void) | undefined;

    void readCameraCheckSnapshot()
      .then(({ snapshot: next, backendRegistered: registered }) => {
        if (disposed) return;
        backendRegisteredRef.current = registered;
        setBackendRegistered(registered);
        if (registered) {
          applySnapshot(next);
          if (
            !effectiveVisibleRef.current &&
            (next.state === 'starting' || next.state === 'previewing')
          ) {
            markIdentitiesRetired(next, null);
            const targets = collectStopIdentities(next, null);
            for (const target of targets) {
              void stopCameraCheck(target).catch(() => {});
            }
          }
        }
      })
      .catch(() => {});

    void watchCameraCheckStatus((next) => {
      if (disposed) return;
      backendRegisteredRef.current = true;
      setBackendRegistered(true);
      const accepted = applySnapshot(next);
      // If a native preview entered starting/previewing while this pane or
      // document is hidden, retire that exact preview immediately.
      if (
        accepted &&
        !effectiveVisibleRef.current &&
        (next.state === 'starting' || next.state === 'previewing')
      ) {
        markIdentitiesRetired(next, null);
        const targets = collectStopIdentities(next, null);
        for (const target of targets) {
          void stopCameraCheck(target).catch(() => {});
        }
      }
    }).then((unlisten) => {
      if (disposed) unlisten();
      else stopStatusWatch = unlisten;
    });

    return () => {
      disposed = true;
      mountedRef.current = false;
      stopStatusWatch?.();
      const targets = collectStopIdentities(
        snapshotRef.current,
        pendingRequestIdRef.current,
      );
      pendingRequestIdRef.current = null;
      if (backendRegisteredRef.current) {
        for (const target of targets) {
          void stopCameraCheck(target).catch(() => {});
        }
      }
    };
  }, [applySnapshot, markIdentitiesRetired]);

  // Explicit Settings pane visibility guard: Settings sections use
  // `hidden={...}` and do not unmount on tab switch.
  useEffect(() => {
    const wasEffective = effectiveVisibleRef.current;
    visiblePropRef.current = visible;
    const nextEffective = visible && isDocumentVisible();
    effectiveVisibleRef.current = nextEffective;
    if (wasEffective && !nextEffective) {
      retireForHidden();
    }
  }, [visible, retireForHidden]);

  // Reactive document visibility and pagehide lifecycle guard: synchronously
  // flips `effectiveVisibleRef` false, retires the active identity, and bumps
  // the visibility epoch so held frame pulls cannot republish and reopening
  // after a failed Stop cannot resume pulls or renew heartbeats.
  useEffect(() => {
    const handleVisibility = () => {
      const nowDocVisible = isDocumentVisible();
      if (!nowDocVisible) {
        retireForHidden();
        setDocVisible(false);
      } else {
        effectiveVisibleRef.current = visiblePropRef.current;
        setDocVisible(true);
      }
    };
    const handlePageHide = () => {
      retireForHidden();
      setDocVisible(false);
    };
    const handlePageShow = () => {
      const nowDocVisible = isDocumentVisible();
      effectiveVisibleRef.current = visiblePropRef.current && nowDocVisible;
      setDocVisible(nowDocVisible);
    };
    document.addEventListener('visibilitychange', handleVisibility);
    window.addEventListener('pagehide', handlePageHide);
    window.addEventListener('pageshow', handlePageShow);
    return () => {
      document.removeEventListener('visibilitychange', handleVisibility);
      window.removeEventListener('pagehide', handlePageHide);
      window.removeEventListener('pageshow', handlePageShow);
    };
  }, [retireForHidden]);

  const isRetiredPreview = retiredVersion >= 0 && isSnapshotRetired(snapshot);

  // Bounded pull-based latest-frame loop: single in-flight read at a time,
  // gated on pane visibility, document visibility, epoch, and non-retired ID.
  useEffect(() => {
    if (
      !effectiveVisible ||
      !backendRegistered ||
      snapshot.state !== 'previewing' ||
      !snapshot.previewId ||
      isRetiredPreview
    ) {
      return;
    }
    const activePreviewId = snapshot.previewId;
    const pullEpoch = visibilityEpochRef.current;
    let cancelled = false;
    let timerId: number | undefined;

    const pullNext = async () => {
      if (
        cancelled ||
        !effectiveVisibleRef.current ||
        visibilityEpochRef.current !== pullEpoch ||
        isSnapshotRetired(snapshotRef.current)
      ) {
        return;
      }
      try {
        const pulled = await pullCameraCheckFrame(
          activePreviewId,
          lastFrameSeqRef.current,
        );
        if (
          cancelled ||
          !mountedRef.current ||
          !effectiveVisibleRef.current ||
          visibilityEpochRef.current !== pullEpoch ||
          isSnapshotRetired(snapshotRef.current)
        ) {
          return;
        }
        if (
          pulled &&
          shouldAcceptCameraFrame(
            effectiveVisibleRef.current,
            snapshotRef.current,
            lastFrameSeqRef.current,
            pulled,
          )
        ) {
          lastFrameSeqRef.current = pulled.seq;
          setFrame(pulled);
        }
      } catch {
        // Ignore transient pull errors; status events report faults or stop.
      }
      if (
        !cancelled &&
        effectiveVisibleRef.current &&
        visibilityEpochRef.current === pullEpoch &&
        snapshotRef.current.state === 'previewing' &&
        snapshotRef.current.previewId === activePreviewId &&
        !isSnapshotRetired(snapshotRef.current)
      ) {
        timerId = window.setTimeout(() => {
          void pullNext();
        }, CAMERA_FRAME_PULL_INTERVAL_MS);
      }
    };

    void pullNext();
    return () => {
      cancelled = true;
      if (timerId !== undefined) window.clearTimeout(timerId);
    };
  }, [
    effectiveVisible,
    backendRegistered,
    snapshot.state,
    snapshot.previewId,
    isRetiredPreview,
    isSnapshotRetired,
  ]);

  // Scoped lease heartbeat while visibly starting or previewing a non-retired
  // identity (reopening after a failed hidden Stop never renews a retired ID).
  useEffect(() => {
    if (
      !effectiveVisible ||
      !backendRegistered ||
      isRetiredPreview ||
      (snapshot.state !== 'starting' && snapshot.state !== 'previewing')
    ) {
      return;
    }
    if (!snapshot.previewId && !snapshot.requestId) return;
    const identity: CameraCheckIdentity = {
      previewId: snapshot.previewId,
      requestId: snapshot.requestId,
    };
    const heartbeatEpoch = visibilityEpochRef.current;

    const intervalId = window.setInterval(() => {
      if (
        !effectiveVisibleRef.current ||
        visibilityEpochRef.current !== heartbeatEpoch ||
        isSnapshotRetired(snapshotRef.current)
      ) {
        return;
      }
      void sendCameraCheckHeartbeat(identity).catch(() => {});
    }, CAMERA_HEARTBEAT_INTERVAL_MS);

    return () => {
      window.clearInterval(intervalId);
    };
  }, [
    effectiveVisible,
    backendRegistered,
    isRetiredPreview,
    isSnapshotRetired,
    snapshot.state,
    snapshot.previewId,
    snapshot.requestId,
  ]);

  const handleStart = (
    deviceId: string | null = preferredDeviceId ?? snapshot.selectedDeviceId,
  ) => {
    if (!backendRegisteredRef.current || !effectiveVisibleRef.current) return;
    const epochAtStart = visibilityEpochRef.current;
    const seq = ++requestSeqRef.current;
    const requestId = nextCameraRequestId();
    pendingRequestIdRef.current = requestId;
    setPendingAction('start');
    setActionError('');
    clearFrame();
    requestAnimationFrame(() => {
      if (mountedRef.current && effectiveVisibleRef.current) {
        stopBtnRef.current?.focus();
      }
    });

    void startCameraCheck(deviceId, requestId)
      .then((next) => {
        if (!mountedRef.current) return;
        const hiddenSinceStart =
          !effectiveVisibleRef.current ||
          visibilityEpochRef.current !== epochAtStart;
        const matchesThisRequest = next.requestId === requestId;
        if (hiddenSinceStart && matchesThisRequest) {
          markIdentitiesRetired(next, requestId);
        }
        applySnapshot(next);
        if (hiddenSinceStart) {
          if (
            matchesThisRequest &&
            (next.state === 'starting' || next.state === 'previewing')
          ) {
            void stopCameraCheck({
              previewId: next.previewId,
              requestId,
            }).catch(() => {});
          }
          return;
        }
        if (matchesThisRequest && next.state === 'previewing') {
          requestAnimationFrame(() => stopBtnRef.current?.focus());
        }
      })
      .catch((err) => {
        if (pendingRequestIdRef.current === requestId) {
          pendingRequestIdRef.current = null;
        }
        if (
          !mountedRef.current ||
          !effectiveVisibleRef.current ||
          visibilityEpochRef.current !== epochAtStart
        ) {
          return;
        }
        setActionError(
          errorMessage(err, 'Could not start the camera preview. Try again.'),
        );
      })
      .finally(() => {
        if (
          pendingRequestIdRef.current === requestId &&
          snapshotRef.current.state !== 'starting'
        ) {
          pendingRequestIdRef.current = null;
        }
        if (mountedRef.current && requestSeqRef.current === seq) {
          setPendingAction(null);
        }
      });
  };

  const handleSelectDevice = (nextDeviceId: string) => {
    setPreferredDeviceId(nextDeviceId);
    const current = snapshotRef.current;
    // Only invoke native device switching when a non-retired active preview
    // owns a previewId; otherwise remember the choice for the next Start.
    if (
      !backendRegisteredRef.current ||
      !effectiveVisibleRef.current ||
      current.state !== 'previewing' ||
      !current.previewId ||
      isSnapshotRetired(current)
    ) {
      return;
    }
    const activePreviewId = current.previewId;
    const epochAtSwitch = visibilityEpochRef.current;
    const seq = ++requestSeqRef.current;
    const requestId = nextCameraRequestId();
    pendingRequestIdRef.current = requestId;
    setPendingAction('switch');
    setActionError('');
    // Clear previous generation's frame immediately before retiring it.
    clearFrame();

    void selectCameraDevice(activePreviewId, nextDeviceId, requestId)
      .then((next) => {
        if (!mountedRef.current) return;
        const hiddenSinceSwitch =
          !effectiveVisibleRef.current ||
          visibilityEpochRef.current !== epochAtSwitch;
        const matchesThisRequest = next.requestId === requestId;
        if (hiddenSinceSwitch && matchesThisRequest) {
          markIdentitiesRetired(next, requestId);
        }
        applySnapshot(next);
        if (hiddenSinceSwitch) {
          if (
            matchesThisRequest &&
            (next.state === 'starting' || next.state === 'previewing')
          ) {
            void stopCameraCheck({
              previewId: next.previewId,
              requestId,
            }).catch(() => {});
          }
        }
      })
      .catch((err) => {
        if (pendingRequestIdRef.current === requestId) {
          pendingRequestIdRef.current = null;
        }
        if (
          !mountedRef.current ||
          !effectiveVisibleRef.current ||
          visibilityEpochRef.current !== epochAtSwitch
        ) {
          return;
        }
        setActionError(
          errorMessage(err, 'Could not switch camera. Try again.'),
        );
      })
      .finally(() => {
        if (
          pendingRequestIdRef.current === requestId &&
          snapshotRef.current.state !== 'starting'
        ) {
          pendingRequestIdRef.current = null;
        }
        if (mountedRef.current && requestSeqRef.current === seq) {
          setPendingAction(null);
        }
      });
  };

  const handleStopClick = () => {
    const targets = collectStopIdentities(
      snapshotRef.current,
      pendingRequestIdRef.current,
    );
    pendingRequestIdRef.current = null;
    sendScopedStops(targets, 'user');
  };

  const handleOpenPrivacySettings = () => {
    setActionError('');
    void openCameraPrivacySettings().catch((err) => {
      setActionError(
        errorMessage(err, 'Could not open Camera privacy settings.'),
      );
    });
  };

  if (!desktop) return null;

  const isPreviewing = snapshot.state === 'previewing';
  const isStarting = snapshot.state === 'starting';
  // Strictly native-confirmed stopping — never inferred from a Stop click.
  const isStopping = snapshot.state === 'stopping';
  const isActive = isPreviewing || isStarting;
  const canCancelPendingStart =
    pendingAction === 'start' && pendingRequestIdRef.current !== null;
  const isUnavailable = !backendRegistered || snapshot.state === 'unavailable';
  const isDenied = snapshot.state === 'denied';
  const isProblem =
    isDenied ||
    snapshot.state === 'missing' ||
    snapshot.state === 'busy' ||
    snapshot.state === 'disconnected' ||
    snapshot.state === 'error';

  const chipClass =
    isPreviewing && !isRetiredPreview
      ? 'camera-chip is-ink'
      : isStarting ||
          isStopping ||
          isRetiredPreview ||
          snapshot.state === 'busy'
        ? 'camera-chip is-amber'
        : isProblem
          ? 'camera-chip is-danger'
          : 'camera-chip';

  const statusText = cameraStateLabel(snapshot.state);
  const osName = platform ? platformName(platform) : 'this platform';
  const displayError = actionError || snapshot.error || '';
  const showPreviewStage =
    effectiveVisible && (isPreviewing || isStarting || isStopping);
  const selectedDeviceValue =
    preferredDeviceId ??
    snapshot.selectedDeviceId ??
    snapshot.devices[0]?.id ??
    '';

  return (
    <section
      className="camera-check-card"
      aria-labelledby={`${id}-heading`}
      data-camera-state={snapshot.state}
      onKeyDown={(event) => {
        if (
          event.key === 'Escape' &&
          (isActive || canCancelPendingStart) &&
          !isStopping
        ) {
          event.preventDefault();
          handleStopClick();
        }
      }}
    >
      <div className="camera-check-head">
        <div className="camera-check-title-block">
          <div className="camera-check-title-row">
            <h3 id={`${id}-heading`}>Camera check</h3>
            <span className={chipClass} role="status">
              {statusText}
            </span>
          </div>
          <p className="camera-check-copy">
            Optional mirrored local preview for checking framing before a call.
            TalkQTE never records video, saves images, or sends camera frames to
            providers. Leaving Settings or starting a live session stops the
            preview.
          </p>
        </div>

        <div className="camera-check-actions">
          {isActive || isStopping || canCancelPendingStart ? (
            <button
              ref={stopBtnRef}
              type="button"
              className="secondary-button"
              disabled={isStopping || pendingAction === 'stop'}
              onClick={handleStopClick}
            >
              <CameraOff size={14} aria-hidden="true" />
              {isStopping ? 'Stopping camera…' : 'Stop camera'}
            </button>
          ) : (
            <button
              ref={startBtnRef}
              type="button"
              className="secondary-button"
              disabled={
                isUnavailable || !snapshot.canStart || pendingAction !== null
              }
              onClick={() => handleStart()}
            >
              <Camera size={14} aria-hidden="true" />
              {isProblem ? 'Try again' : 'Check camera'}
            </button>
          )}
        </div>
      </div>

      {isUnavailable && (
        <div className="camera-check-banner" role="status">
          <p className="camera-check-banner-title">
            Camera check is not available in this build yet
          </p>
          <p>
            {displayError ||
              (platform && platform.os !== 'macos'
                ? `Optional local camera preview is not available on ${osName} yet.`
                : 'Native camera preview is not registered in this build or is disabled in lab runs. No camera permission has been requested.')}
          </p>
        </div>
      )}

      {!isUnavailable && snapshot.devices.length > 0 && (
        <div className="camera-check-controls-row">
          <div className="camera-device-field">
            <label htmlFor={`${id}-device`}>Camera</label>
            <select
              id={`${id}-device`}
              value={selectedDeviceValue}
              disabled={
                isStopping ||
                isStarting ||
                isRetiredPreview ||
                pendingAction !== null
              }
              onChange={(event) => handleSelectDevice(event.target.value)}
            >
              {snapshot.devices.map((device) => (
                <option key={device.id} value={device.id}>
                  {device.label}
                  {device.isDefault ? ' (Default)' : ''}
                </option>
              ))}
            </select>
          </div>
          {snapshot.activeDeviceLabel && (isPreviewing || isStopping) && (
            <p className="camera-check-footnote" role="status">
              {isStopping ? 'Stopping: ' : 'Using: '}
              <bdi>{snapshot.activeDeviceLabel}</bdi>
            </p>
          )}
        </div>
      )}

      {showPreviewStage && (
        <div
          className="camera-preview-stage"
          role="region"
          aria-label="Local camera preview"
          aria-busy={isStarting || isStopping}
        >
          {isStopping ? (
            <div className="camera-preview-overlay" role="status">
              <strong>Stopping camera…</strong>
              <p>
                Waiting for native camera cleanup to finish before showing Off.
              </p>
            </div>
          ) : isRetiredPreview ? (
            <div className="camera-preview-overlay" role="status">
              <strong>Preview paused after leaving</strong>
              <p>
                Waiting for native camera stop to finish. Press Stop camera to
                retry.
              </p>
            </div>
          ) : isPreviewing && frame ? (
            <>
              <img
                src={frame.dataUrl}
                alt="Mirrored local camera preview"
                className={`camera-preview-image${snapshot.mirrored ? ' is-mirrored' : ''}`}
                width={frame.width}
                height={frame.height}
              />
              <span className="camera-preview-badge">
                {snapshot.mirrored
                  ? 'Mirrored · Local only'
                  : 'Local preview only'}
              </span>
            </>
          ) : isPreviewing ? (
            <div className="camera-preview-overlay" role="status">
              <strong>Waiting for first local frame…</strong>
              <p>Mirrored preview stays strictly on this device.</p>
            </div>
          ) : (
            <div className="camera-preview-overlay" role="status">
              <strong>Starting local camera preview…</strong>
              <p>
                No video is recorded or uploaded. Press Stop camera or Escape to
                cancel.
              </p>
            </div>
          )}
        </div>
      )}

      {isDenied && (
        <div className="camera-check-banner is-danger" role="alert">
          <p className="camera-check-banner-title">Camera access was denied</p>
          <p>
            {displayError ||
              'Allow camera access for TalkQTE in System Settings → Privacy & Security → Camera, then press Try again.'}
          </p>
          {(!platform || platform.os === 'macos') && (
            <div className="camera-check-actions">
              <button
                type="button"
                className="secondary-button"
                onClick={handleOpenPrivacySettings}
              >
                Open Camera privacy settings
              </button>
            </div>
          )}
        </div>
      )}

      {snapshot.state === 'missing' && (
        <div className="camera-check-banner is-danger" role="alert">
          <p className="camera-check-banner-title">No camera detected</p>
          <p>
            {displayError ||
              'Connect a camera and press Try again to preview locally.'}
          </p>
        </div>
      )}

      {snapshot.state === 'busy' && (
        <div className="camera-check-banner is-amber" role="alert">
          <p className="camera-check-banner-title">
            Camera check is unavailable right now
          </p>
          <p>
            {displayError ||
              'The camera is currently busy or a live session, microphone check, or dictation is active. Stop that activity or choose another camera, then try again.'}
          </p>
        </div>
      )}

      {snapshot.state === 'disconnected' && (
        <div className="camera-check-banner is-danger" role="alert">
          <p className="camera-check-banner-title">Camera disconnected</p>
          <p>
            {displayError ||
              'The active camera was unplugged or stopped responding. Reconnect or choose another camera to try again.'}
          </p>
        </div>
      )}

      {!isUnavailable &&
        !isDenied &&
        snapshot.state !== 'missing' &&
        snapshot.state !== 'busy' &&
        snapshot.state !== 'disconnected' &&
        displayError && (
          <div className="camera-check-banner is-danger" role="alert">
            <p>{displayError}</p>
          </div>
        )}

      <p className="camera-check-footnote">
        Preview is off by default, pre-call only, and stops automatically when
        you switch Settings sections or leave Settings. It does not start audio
        capture, call detection, or AI cue processing.
      </p>
    </section>
  );
}
