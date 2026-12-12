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
import { useBodyEscape } from '../lib/useBodyEscape';
import './camera-check.css';

interface AuthorizedPreviewOwner {
  previewId: string | null;
  requestId: string | null;
}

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

/** True only when `snap` belongs to the single preview explicitly started or
 * switched by THIS visibly-open mounted instance. A fresh mount (e.g. after
 * sidebar navigation unmounted Settings) starts with `owner = null` and never
 * adopts an unstopped native preview for pulls or lease heartbeats. */
function isSnapshotAuthorized(
  snap: CameraCheckSnapshot,
  owner: AuthorizedPreviewOwner | null,
): boolean {
  if (!owner) return false;
  if (snap.state !== 'starting' && snap.state !== 'previewing') return false;
  if (owner.previewId !== null && snap.previewId === owner.previewId) {
    return true;
  }
  if (owner.requestId !== null && snap.requestId === owner.requestId) {
    return true;
  }
  return false;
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
 * - Uses explicit current-owner authorization (`authorizedOwner`): starts `null`
 *   on every mount and clears synchronously on tab hide, document hide,
 *   pagehide, Stop, or unmount. If a hidden or unmount Stop fails, reopening
 *   the document, Settings tab, or Settings view never adopts the old preview
 *   for frame pulls or lease heartbeats while preserving honest native state
 *   and retryable scoped Stop.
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
  const [authorizedOwner, setAuthorizedOwner] =
    useState<AuthorizedPreviewOwner | null>(null);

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
  const authorizedOwnerRef = useRef<AuthorizedPreviewOwner | null>(null);
  const lastFrameSeqRef = useRef(0);
  const visibilityEpochRef = useRef(0);
  const requestSeqRef = useRef(0);
  const pendingRequestIdRef = useRef<string | null>(null);
  const focusStartAfterStopRef = useRef(false);
  const startBtnRef = useRef<HTMLButtonElement>(null);
  const stopBtnRef = useRef<HTMLButtonElement>(null);

  const updateAuthorizedOwner = useCallback(
    (nextOwner: AuthorizedPreviewOwner | null) => {
      authorizedOwnerRef.current = nextOwner;
      setAuthorizedOwner(nextOwner);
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

      // Upgrade pending request authorization with its confirmed previewId once
      // native echoes that exact requestId while visibly open; revoke owner
      // once native transitions out of active states.
      const currentOwner = authorizedOwnerRef.current;
      if (next.state !== 'starting' && next.state !== 'previewing') {
        if (currentOwner !== null && pendingRequestIdRef.current === null) {
          updateAuthorizedOwner(null);
        }
      } else if (
        currentOwner !== null &&
        currentOwner.requestId !== null &&
        next.requestId === currentOwner.requestId &&
        next.previewId !== null &&
        currentOwner.previewId !== next.previewId &&
        effectiveVisibleRef.current
      ) {
        updateAuthorizedOwner({
          previewId: next.previewId,
          requestId: currentOwner.requestId,
        });
      }

      if (
        !effectiveVisibleRef.current ||
        next.state !== 'previewing' ||
        next.previewId !== prevPreviewId ||
        !isSnapshotAuthorized(next, authorizedOwnerRef.current)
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
    [clearFrame, updateAuthorizedOwner],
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
    updateAuthorizedOwner(null);
    clearFrame();
    const targets = collectStopIdentities(
      snapshotRef.current,
      pendingRequestIdRef.current,
    );
    pendingRequestIdRef.current = null;
    if (targets.length > 0) {
      sendScopedStops(targets, 'hidden');
    }
  }, [clearFrame, sendScopedStops, updateAuthorizedOwner]);

  // Passive mount read + main-window-only status listener (zero enumeration).
  // `authorizedOwner` starts `null`, so passive reads never adopt an unstopped
  // preview left over from an earlier mount or failed unmount Stop.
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
      // document is hidden, revoke authorization and retire it immediately.
      if (
        accepted &&
        !effectiveVisibleRef.current &&
        (next.state === 'starting' || next.state === 'previewing')
      ) {
        updateAuthorizedOwner(null);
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
      authorizedOwnerRef.current = null;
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
  }, [applySnapshot, updateAuthorizedOwner]);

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
  // clears owner authorization, flips `effectiveVisibleRef` false, and bumps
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

  const isAuthorizedPreview = isSnapshotAuthorized(snapshot, authorizedOwner);
  const isUnownedActive =
    (snapshot.state === 'starting' || snapshot.state === 'previewing') &&
    !isAuthorizedPreview;

  // Bounded pull-based latest-frame loop: single in-flight read at a time,
  // gated on pane visibility, document visibility, epoch, and explicit owner.
  useEffect(() => {
    if (
      !effectiveVisible ||
      !backendRegistered ||
      snapshot.state !== 'previewing' ||
      !snapshot.previewId ||
      !isAuthorizedPreview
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
        !isSnapshotAuthorized(snapshotRef.current, authorizedOwnerRef.current)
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
          !isSnapshotAuthorized(snapshotRef.current, authorizedOwnerRef.current)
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
        isSnapshotAuthorized(snapshotRef.current, authorizedOwnerRef.current)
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
    isAuthorizedPreview,
  ]);

  // Scoped lease heartbeat while visibly starting or previewing an explicitly
  // authorized preview owned by this mounted instance.
  useEffect(() => {
    if (
      !effectiveVisible ||
      !backendRegistered ||
      !isAuthorizedPreview ||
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
        !isSnapshotAuthorized(snapshotRef.current, authorizedOwnerRef.current)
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
    isAuthorizedPreview,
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
    updateAuthorizedOwner({ previewId: null, requestId });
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
        const stillCurrentOwner =
          requestSeqRef.current === seq &&
          authorizedOwnerRef.current?.requestId === requestId;
        if (hiddenSinceStart || !stillCurrentOwner) {
          if (
            hiddenSinceStart &&
            authorizedOwnerRef.current?.requestId === requestId
          ) {
            updateAuthorizedOwner(null);
          }
          applySnapshot(next);
          if (
            hiddenSinceStart &&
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
        const accepted = applySnapshot(next);
        if (
          accepted &&
          matchesThisRequest &&
          next.state !== 'starting' &&
          next.state !== 'previewing' &&
          authorizedOwnerRef.current?.requestId === requestId
        ) {
          updateAuthorizedOwner(null);
        }
        if (accepted && matchesThisRequest && next.state === 'previewing') {
          requestAnimationFrame(() => stopBtnRef.current?.focus());
        }
      })
      .catch((err) => {
        if (pendingRequestIdRef.current === requestId) {
          pendingRequestIdRef.current = null;
        }
        if (authorizedOwnerRef.current?.requestId === requestId) {
          updateAuthorizedOwner(null);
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
    // Only invoke native device switching when this visibly-open instance owns
    // an authorized active preview; otherwise remember the choice for Start.
    if (
      !backendRegisteredRef.current ||
      !effectiveVisibleRef.current ||
      current.state !== 'previewing' ||
      !current.previewId ||
      !isSnapshotAuthorized(current, authorizedOwnerRef.current)
    ) {
      return;
    }
    const activePreviewId = current.previewId;
    const epochAtSwitch = visibilityEpochRef.current;
    const seq = ++requestSeqRef.current;
    const requestId = nextCameraRequestId();
    pendingRequestIdRef.current = requestId;
    updateAuthorizedOwner({ previewId: null, requestId });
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
        const stillCurrentOwner =
          requestSeqRef.current === seq &&
          authorizedOwnerRef.current?.requestId === requestId;
        if (hiddenSinceSwitch || !stillCurrentOwner) {
          if (
            hiddenSinceSwitch &&
            authorizedOwnerRef.current?.requestId === requestId
          ) {
            updateAuthorizedOwner(null);
          }
          applySnapshot(next);
          if (
            hiddenSinceSwitch &&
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
        const accepted = applySnapshot(next);
        if (
          accepted &&
          matchesThisRequest &&
          next.state !== 'starting' &&
          next.state !== 'previewing' &&
          authorizedOwnerRef.current?.requestId === requestId
        ) {
          updateAuthorizedOwner(null);
        }
      })
      .catch((err) => {
        if (pendingRequestIdRef.current === requestId) {
          pendingRequestIdRef.current = null;
        }
        if (authorizedOwnerRef.current?.requestId === requestId) {
          updateAuthorizedOwner(null);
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
    updateAuthorizedOwner(null);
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

  // Escape stops an active preview or a pending start. Escape on the body
  // counts too: macOS WebKit leaves focus there after a mouse click on the
  // card's buttons.
  const stopOnEscape = (): boolean => {
    const state = snapshot.state;
    const stoppable =
      state === 'previewing' ||
      state === 'starting' ||
      (pendingAction === 'start' && pendingRequestIdRef.current !== null);
    if (!stoppable || state === 'stopping') return false;
    handleStopClick();
    return true;
  };
  useBodyEscape(
    snapshot.state === 'previewing' ||
      snapshot.state === 'starting' ||
      pendingAction === 'start',
    stopOnEscape,
  );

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
    isPreviewing && !isUnownedActive
      ? 'camera-chip is-ink'
      : isStarting || isStopping || isUnownedActive || snapshot.state === 'busy'
        ? 'camera-chip is-amber'
        : isProblem
          ? 'camera-chip is-danger'
          : 'camera-chip';

  const statusText = isUnownedActive
    ? 'Camera may still be active'
    : cameraStateLabel(snapshot.state);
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
        if (event.key === 'Escape' && stopOnEscape()) event.preventDefault();
      }}
    >
      <div className="camera-check-head">
        <div className="camera-check-title-block">
          <div className="camera-check-title-row">
            <h4 className="camera-check-title" id={`${id}-heading`}>
              Camera check
            </h4>
            <span className={chipClass} role="status">
              {statusText}
            </span>
          </div>
          <p className="camera-check-copy">
            A mirrored preview to check your framing. Never recorded, saved, or
            sent; stops when you leave Settings or start a session.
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
            {platform && platform.os !== 'macos'
              ? `Camera check is not available on ${osName} yet`
              : 'Camera check is not available right now'}
          </p>
          <p>
            {displayError ||
              (platform && platform.os !== 'macos'
                ? `Optional local camera preview is not available on ${osName} yet.`
                : 'TalkQTE could not open camera preview. Leave Settings and open it again to retry. No camera permission has been requested.')}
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
                isUnownedActive ||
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
          ) : isUnownedActive ? (
            <div className="camera-preview-overlay" role="status">
              <strong>Preview paused</strong>
              <p>
                Camera release is not confirmed yet and no frames are shown.
                Press Stop camera to retry.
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
              (platform?.os === 'windows'
                ? 'Allow camera access for desktop apps in Settings → Privacy & security → Camera, then press Try again.'
                : 'Allow camera access for TalkQTE in System Settings → Privacy & Security → Camera, then press Try again.')}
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
    </section>
  );
}
