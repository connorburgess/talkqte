// Fictional local camera-check host fixture for browser tests.
// Wraps native-microphone and intercepts strictly the 7 camera_check_* /
// open_camera_settings IPC commands plus `camera-check:changed` events.
// Never opens real camera hardware or triggers OS TCC prompts.
import './native-microphone';
import { emit } from '@tauri-apps/api/event';
import type {
  CameraCheckFrame,
  CameraCheckSnapshot,
  CameraCheckState,
  CameraDeviceSummary,
} from '../../src/lib/cameraCheck';

// Fallback 160-byte synthetic baseline JPEG (1x1) if canvas is unavailable.
const FALLBACK_JPEG_B64 =
  '/9j/4AAQSkZJRgABAQAAAQABAAD/2wBDAAgGBgcGBQgHBwcJCQgKDBQNDAsLDBkSEw8UHRofHh0aHBwgJC4nICIsIxwcKDcpLDAxNDQ0Hyc5PTgyPC4zNDL/wAALCAABAAEBAREA/8QAFAABAAAAAAAAAAAAAAAAAAAACf/EABQQAQAAAAAAAAAAAAAAAAAAAAD/2gAIAQEAAD8AVN//2Q==';

// Generates a deterministic 320x240 asymmetric synthetic framing pattern JPEG
// (no real photo): warm amber beacon + chevron on SOURCE-LEFT (flips to RIGHT
// when CSS `scaleX(-1)` mirrors the preview) and teal marker on SOURCE-BOTTOM-RIGHT
// (flips to bottom-left), proving mirroring, crop, and aspect-ratio layout.
function buildAsymmetricSyntheticJpeg(): {
  dataUrl: string;
  jpegBytes: number;
} {
  try {
    const canvas = document.createElement('canvas');
    canvas.width = 320;
    canvas.height = 240;
    const ctx = canvas.getContext('2d');
    if (ctx) {
      ctx.fillStyle = '#1b222c';
      ctx.fillRect(0, 0, 320, 240);
      ctx.strokeStyle = '#2d3748';
      ctx.lineWidth = 1;
      for (let x = 40; x < 320; x += 40) {
        ctx.beginPath();
        ctx.moveTo(x, 0);
        ctx.lineTo(x, 240);
        ctx.stroke();
      }
      for (let y = 40; y < 240; y += 40) {
        ctx.beginPath();
        ctx.moveTo(0, y);
        ctx.lineTo(320, y);
        ctx.stroke();
      }
      ctx.strokeStyle = '#4a5568';
      ctx.setLineDash([4, 4]);
      ctx.strokeRect(80, 50, 160, 140);
      ctx.setLineDash([]);
      // Asymmetric warm amber bar + chevron on source-left (renders right when mirrored).
      ctx.fillStyle = '#d97706';
      ctx.fillRect(14, 18, 22, 204);
      ctx.fillStyle = '#fbbf24';
      ctx.beginPath();
      ctx.moveTo(46, 26);
      ctx.lineTo(78, 44);
      ctx.lineTo(46, 62);
      ctx.closePath();
      ctx.fill();
      // Cool teal circle in source-bottom-right (renders bottom-left when mirrored).
      ctx.fillStyle = '#38bdf8';
      ctx.beginPath();
      ctx.arc(282, 200, 16, 0, Math.PI * 2);
      ctx.fill();
      // Stylized geometric head-and-shoulders framing guide.
      ctx.fillStyle = '#cbd5e1';
      ctx.beginPath();
      ctx.arc(166, 98, 26, 0, Math.PI * 2);
      ctx.fill();
      ctx.fillStyle = '#94a3b8';
      ctx.beginPath();
      ctx.ellipse(166, 176, 56, 38, 0, Math.PI, 0, false);
      ctx.fill();

      const dataUrl = canvas.toDataURL('image/jpeg', 0.82);
      if (dataUrl.startsWith('data:image/jpeg;base64,')) {
        const b64 = dataUrl.slice('data:image/jpeg;base64,'.length);
        const padding = b64.endsWith('==') ? 2 : b64.endsWith('=') ? 1 : 0;
        const jpegBytes = Math.floor((b64.length * 3) / 4) - padding;
        if (
          jpegBytes > 0 &&
          jpegBytes <= 64 * 1024 &&
          dataUrl.length <= 88 * 1024
        ) {
          return { dataUrl, jpegBytes };
        }
      }
    }
  } catch {
    // Fall back to minimal baseline JPEG.
  }
  return {
    dataUrl: `data:image/jpeg;base64,${FALLBACK_JPEG_B64}`,
    jpegBytes: 160,
  };
}

const SYNTHETIC_FRAME_ASSET = buildAsymmetricSyntheticJpeg();
const SYNTHETIC_JPEG_DATA_URL = SYNTHETIC_FRAME_ASSET.dataUrl;
const SYNTHETIC_JPEG_BYTES = SYNTHETIC_FRAME_ASSET.jpegBytes;

const FICTIONAL_DEVICES: CameraDeviceSummary[] = [
  { id: 'cam-1', label: 'Studio FaceTime Camera (Fictional)', isDefault: true },
  { id: 'cam-2', label: 'Desk USB Webcam (Fictional)', isDefault: false },
];

type CameraMode =
  | 'ready'
  | 'unavailable'
  | 'denied'
  | 'missing'
  | 'busy-live'
  | 'busy-mic'
  | 'busy-dictation'
  | 'busy-hardware';

interface HeldOperation {
  resolve: () => void;
}

declare global {
  interface Window {
    cameraCheckConfig?: {
      mode?: CameraMode;
      unavailableReason?: string;
      controllerId?: number;
      unregistered?: boolean;
    };
    cameraCheckTest?: {
      snapshot: () => CameraCheckSnapshot;
      calls: () => { cmd: string; args: Record<string, unknown> }[];
      clearCalls: () => void;
      openSettingsCalls: () => number;
      setMode: (mode: CameraMode, reason?: string) => void;
      holdNextStart: (opts?: { afterReservation?: boolean }) => void;
      releaseHeldStart: () => Promise<void>;
      holdNextSelect: (opts?: { afterReservation?: boolean }) => void;
      releaseHeldSelect: () => Promise<void>;
      holdNextStop: () => void;
      releaseHeldStop: () => Promise<void>;
      failNextStop: (message?: string) => void;
      holdNextFrame: () => void;
      releaseHeldFrame: () => Promise<void>;
      setNextFrameOverride: (frame: unknown) => void;
      emitDisconnect: () => Promise<void>;
      emitRawSnapshot: (snap: CameraCheckSnapshot) => Promise<void>;
      completeLiveStop: () => Promise<void>;
    };
  }
}

const config = window.cameraCheckConfig ?? {};
const controllerId = config.controllerId ?? 7;
const unregistered = config.unregistered ?? false;

let mode: CameraMode = config.mode ?? 'ready';
let unavailableReason =
  config.unavailableReason ??
  'Local camera preview is available on macOS only.';

let revision = 1;
let nextGeneration = 0;
let activeGeneration = 0;
let activePreviewId: string | null = null;
let activeRequestId: string | null = null;
let state: CameraCheckState = mode === 'unavailable' ? 'unavailable' : 'off';
let devices: CameraDeviceSummary[] = [];
let selectedDeviceId: string | null = null;
let activeDeviceLabel: string | null = null;
let errorText: string | null =
  mode === 'unavailable' ? unavailableReason : null;
let frameSeq = 0;
let inFlightStart = false;
let cleanupInFlight = false;
const cancelledNonces = new Set<string>();

let openSettingsCount = 0;
const calls: { cmd: string; args: Record<string, unknown> }[] = [];

// Hold/fault controls for deterministic race & lifecycle testing.
let holdStartConfig: { afterReservation: boolean } | null = null;
let heldStart: HeldOperation | null = null;
let holdSelectConfig: { afterReservation: boolean } | null = null;
let heldSelect: HeldOperation | null = null;
let holdStopFlag = false;
let heldStop: HeldOperation | null = null;
let failStopMessage: string | null = null;
let holdFrameFlag = false;
let heldFrame: HeldOperation | null = null;
let nextFrameOverride: { hasValue: boolean; value: unknown } = {
  hasValue: false,
  value: null,
};

function isBusyHw(): boolean {
  return (
    cleanupInFlight ||
    inFlightStart ||
    state === 'starting' ||
    state === 'previewing' ||
    state === 'stopping'
  );
}

function buildSnapshot(): CameraCheckSnapshot {
  return {
    revision,
    controllerId,
    previewId: activePreviewId,
    requestId: activeRequestId,
    state,
    devices: structuredClone(devices),
    selectedDeviceId,
    activeDeviceLabel,
    mirrored: true,
    canStart: mode !== 'unavailable' && !isBusyHw() && state !== 'unavailable',
    error: errorText,
  };
}

async function emitSnapshot(): Promise<CameraCheckSnapshot> {
  const snap = buildSnapshot();
  await emit('camera-check:changed', snap);
  return snap;
}

function clearActiveFields(clearDevices: boolean): void {
  activeGeneration = 0;
  activePreviewId = null;
  activeRequestId = null;
  activeDeviceLabel = null;
  frameSeq = 0;
  if (clearDevices) {
    devices = [];
    selectedDeviceId = null;
  }
}

function matchesIdentity(
  previewId: string | null,
  requestId: string | null,
): boolean {
  if (state !== 'starting' && state !== 'previewing') return false;
  const previewMatches = previewId !== null && activePreviewId === previewId;
  const requestMatches = requestId !== null && activeRequestId === requestId;
  if (previewId !== null && requestId !== null) {
    return previewMatches && requestMatches;
  }
  if (previewId !== null) return previewMatches;
  if (requestId !== null) return requestMatches;
  return false;
}

function preCallBusyReason(): string | null {
  if (mode === 'busy-live') {
    return 'Stop the active live session before starting camera preview.';
  }
  if (mode === 'busy-mic') {
    return 'Stop the microphone check before starting camera preview.';
  }
  if (mode === 'busy-dictation') {
    return 'Stop note dictation before starting camera preview.';
  }
  return null;
}

async function finishStartWorker(
  generation: number,
  requestedDeviceId: string | null,
): Promise<void> {
  inFlightStart = false;
  const stillCurrent = activeGeneration === generation && state === 'starting';
  if (!stillCurrent) {
    if (state === 'stopping' && !cleanupInFlight && !inFlightStart) {
      state = 'off';
      errorText = null;
      clearActiveFields(true);
      revision += 1;
      await emitSnapshot();
    }
    return;
  }

  if (mode === 'denied') {
    state = 'denied';
    errorText =
      'Camera permission is off. Allow TalkQTE in System Settings → Privacy & Security → Camera, then try again.';
    clearActiveFields(true);
    revision += 1;
    await emitSnapshot();
    return;
  }
  if (mode === 'missing') {
    state = 'missing';
    errorText =
      'No camera was found on this Mac. Connect a camera and try again.';
    clearActiveFields(true);
    revision += 1;
    await emitSnapshot();
    return;
  }
  if (mode === 'busy-hardware') {
    state = 'busy';
    errorText =
      'The selected camera is currently busy or unavailable. Try another camera or try again.';
    devices = structuredClone(FICTIONAL_DEVICES);
    activeGeneration = 0;
    activePreviewId = null;
    activeRequestId = null;
    activeDeviceLabel = null;
    frameSeq = 0;
    revision += 1;
    await emitSnapshot();
    return;
  }
  if (mode === 'unavailable') {
    state = 'unavailable';
    errorText = unavailableReason;
    clearActiveFields(true);
    revision += 1;
    await emitSnapshot();
    return;
  }

  devices = structuredClone(FICTIONAL_DEVICES);
  const chosen = devices.find((d) => d.id === requestedDeviceId) ?? devices[0];
  selectedDeviceId = chosen.id;
  activeDeviceLabel = chosen.label;
  state = 'previewing';
  errorText = null;
  revision += 1;
  await emitSnapshot();
}

function waitForRelease(setter: (op: HeldOperation) => void): Promise<void> {
  return new Promise<void>((resolve) => {
    setter({ resolve });
  });
}

const internals = (
  window as unknown as {
    __TAURI_INTERNALS__: {
      invoke: (cmd: string, args?: Record<string, unknown>) => Promise<unknown>;
    };
  }
).__TAURI_INTERNALS__;

const originalInvoke = internals.invoke;

internals.invoke = async (cmd: string, args: Record<string, unknown> = {}) => {
  const isCameraCmd =
    cmd.startsWith('camera_check_') || cmd === 'open_camera_settings';
  if (!isCameraCmd) {
    return originalInvoke(cmd, args);
  }

  calls.push({ cmd, args: structuredClone(args) });

  if (unregistered) {
    throw new Error(`Command ${cmd} not found`);
  }

  switch (cmd) {
    case 'camera_check_snapshot':
      return buildSnapshot();

    case 'open_camera_settings':
      openSettingsCount += 1;
      return undefined;

    case 'camera_check_start': {
      const deviceId = typeof args.deviceId === 'string' ? args.deviceId : null;
      const requestId =
        typeof args.requestId === 'string' ? args.requestId : null;

      const startHold = holdStartConfig;
      holdStartConfig = null;

      if (startHold && !startHold.afterReservation) {
        await waitForRelease((op) => {
          heldStart = op;
        });
      }

      if (mode === 'unavailable') {
        return buildSnapshot();
      }
      if (requestId && cancelledNonces.delete(requestId)) {
        return buildSnapshot();
      }
      const busyReason = preCallBusyReason();
      if (busyReason) {
        if (!isBusyHw()) {
          state = 'busy';
          errorText = busyReason;
          clearActiveFields(false);
          revision += 1;
        }
        return emitSnapshot();
      }
      if (isBusyHw()) {
        throw new Error(
          'Camera preview is already starting, active, or stopping. Wait a moment or stop the current preview first.',
        );
      }

      nextGeneration += 1;
      const generation = nextGeneration;
      activeGeneration = generation;
      activePreviewId = `cam-${controllerId}-${generation}`;
      activeRequestId = requestId;
      inFlightStart = true;
      state = 'starting';
      selectedDeviceId = deviceId;
      activeDeviceLabel = null;
      errorText = null;
      frameSeq = 0;
      revision += 1;
      const startingSnap = await emitSnapshot();

      if (startHold && startHold.afterReservation) {
        await waitForRelease((op) => {
          heldStart = op;
        });
        await finishStartWorker(generation, deviceId);
        return startingSnap;
      }

      queueMicrotask(() => {
        void finishStartWorker(generation, deviceId);
      });
      return startingSnap;
    }

    case 'camera_check_select_device': {
      const previewId = String(args.previewId ?? '');
      const deviceId = String(args.deviceId ?? '');
      const requestId =
        typeof args.requestId === 'string' ? args.requestId : null;

      const selectHold = holdSelectConfig;
      holdSelectConfig = null;

      if (selectHold && !selectHold.afterReservation) {
        await waitForRelease((op) => {
          heldSelect = op;
        });
      }

      if (mode === 'unavailable') {
        throw new Error(unavailableReason);
      }
      if (
        activePreviewId !== previewId ||
        state !== 'previewing' ||
        cleanupInFlight ||
        inFlightStart
      ) {
        throw new Error('That camera preview is no longer active.');
      }
      const busyReason = preCallBusyReason();
      if (busyReason) {
        throw new Error(busyReason);
      }
      if (requestId && cancelledNonces.delete(requestId)) {
        return buildSnapshot();
      }
      if (!devices.some((d) => d.id === deviceId)) {
        throw new Error('Selected camera is not available.');
      }

      nextGeneration += 1;
      const generation = nextGeneration;
      activeGeneration = generation;
      activePreviewId = `cam-${controllerId}-${generation}`;
      activeRequestId = requestId;
      inFlightStart = true;
      state = 'starting';
      selectedDeviceId = deviceId;
      activeDeviceLabel = null;
      errorText = null;
      frameSeq = 0;
      revision += 1;
      const startingSnap = buildSnapshot();

      if (selectHold && selectHold.afterReservation) {
        // Hold BEFORE returning the IPC response, simulating the exact race
        // where native already reserved the new switch identity while the
        // frontend snapshot still shows the previous previewId/requestId.
        // When stop({ requestId }) cancels it, cleanup finishes to `off` so a
        // later preview can start before this stale IPC reply finally resolves.
        await waitForRelease((op) => {
          heldSelect = op;
        });
        await finishStartWorker(generation, deviceId);
        return startingSnap;
      }

      await emitSnapshot();
      queueMicrotask(() => {
        void finishStartWorker(generation, deviceId);
      });
      return startingSnap;
    }

    case 'camera_check_stop': {
      if (failStopMessage !== null) {
        const msg = failStopMessage;
        failStopMessage = null;
        throw new Error(msg);
      }
      const previewId =
        typeof args.previewId === 'string' ? args.previewId : null;
      const requestId =
        typeof args.requestId === 'string' ? args.requestId : null;

      if (!previewId && !requestId) {
        throw new Error('Stop requires previewId or requestId.');
      }

      if (!matchesIdentity(previewId, requestId)) {
        if (requestId) cancelledNonces.add(requestId);
        return buildSnapshot();
      }

      const wasPreviewing = state === 'previewing';
      activeGeneration = 0;
      frameSeq = 0;
      errorText = null;

      if (wasPreviewing) {
        state = 'stopping';
        cleanupInFlight = true;
        revision += 1;
        const stoppingSnap = await emitSnapshot();

        const shouldHold = holdStopFlag;
        holdStopFlag = false;
        const finishStop = async () => {
          cleanupInFlight = false;
          if (!inFlightStart) {
            state = 'off';
            clearActiveFields(true);
            revision += 1;
            await emitSnapshot();
          }
        };
        if (shouldHold) {
          void waitForRelease((op) => {
            heldStop = op;
          }).then(finishStop);
        } else {
          queueMicrotask(() => {
            void finishStop();
          });
        }
        return stoppingSnap;
      }

      if (inFlightStart) {
        state = 'stopping';
        revision += 1;
        const stoppingSnap = await emitSnapshot();
        if (heldSelect) {
          // Simulate native worker observing cancellation and releasing to Off
          // while the old select IPC reply promise is still delayed in transit.
          queueMicrotask(() => {
            void finishStartWorker(activeGeneration || nextGeneration, null);
          });
        }
        return stoppingSnap;
      }

      state = 'off';
      clearActiveFields(true);
      revision += 1;
      return emitSnapshot();
    }

    case 'camera_check_frame': {
      const previewId = String(args.previewId ?? '');
      const afterSeq = Number(args.afterSeq ?? 0);

      if (holdFrameFlag) {
        holdFrameFlag = false;
        const snapshotPreviewId = previewId;
        await waitForRelease((op) => {
          heldFrame = op;
        });
        frameSeq += 1;
        return {
          previewId: snapshotPreviewId,
          seq: Math.max(frameSeq, afterSeq + 1),
          width: 320,
          height: 240,
          mime: 'image/jpeg',
          jpegBytes: SYNTHETIC_JPEG_BYTES,
          dataUrl: SYNTHETIC_JPEG_DATA_URL,
        } satisfies CameraCheckFrame;
      }

      if (nextFrameOverride.hasValue) {
        const overridden = nextFrameOverride.value;
        nextFrameOverride = { hasValue: false, value: null };
        return overridden;
      }

      if (state !== 'previewing' || activePreviewId !== previewId) {
        return null;
      }
      frameSeq = Math.max(frameSeq + 1, afterSeq + 1);
      return {
        previewId,
        seq: frameSeq,
        width: 320,
        height: 240,
        mime: 'image/jpeg',
        jpegBytes: SYNTHETIC_JPEG_BYTES,
        dataUrl: SYNTHETIC_JPEG_DATA_URL,
      } satisfies CameraCheckFrame;
    }

    case 'camera_check_heartbeat': {
      const previewId =
        typeof args.previewId === 'string' ? args.previewId : null;
      const requestId =
        typeof args.requestId === 'string' ? args.requestId : null;
      return matchesIdentity(previewId, requestId);
    }

    default:
      throw new Error(`Unsupported camera check command: ${cmd}`);
  }
};

window.cameraCheckTest = {
  snapshot: () => buildSnapshot(),
  calls: () => structuredClone(calls),
  clearCalls: () => {
    calls.length = 0;
  },
  openSettingsCalls: () => openSettingsCount,
  setMode: (nextMode, reason) => {
    mode = nextMode;
    if (reason) unavailableReason = reason;
    if (nextMode === 'unavailable') {
      state = 'unavailable';
      errorText = unavailableReason;
      clearActiveFields(true);
      revision += 1;
      void emitSnapshot();
    }
  },
  holdNextStart: (opts = {}) => {
    holdStartConfig = { afterReservation: opts.afterReservation === true };
  },
  releaseHeldStart: async () => {
    const op = heldStart;
    heldStart = null;
    op?.resolve();
    await new Promise((r) => setTimeout(r, 20));
  },
  holdNextSelect: (opts = {}) => {
    holdSelectConfig = { afterReservation: opts.afterReservation === true };
  },
  releaseHeldSelect: async () => {
    const op = heldSelect;
    heldSelect = null;
    op?.resolve();
    await new Promise((r) => setTimeout(r, 20));
  },
  holdNextStop: () => {
    holdStopFlag = true;
  },
  releaseHeldStop: async () => {
    const op = heldStop;
    heldStop = null;
    op?.resolve();
    await new Promise((r) => setTimeout(r, 20));
  },
  failNextStop: (message = 'Could not stop the camera preview.') => {
    failStopMessage = message;
  },
  holdNextFrame: () => {
    holdFrameFlag = true;
  },
  releaseHeldFrame: async () => {
    const op = heldFrame;
    heldFrame = null;
    op?.resolve();
    await new Promise((r) => setTimeout(r, 20));
  },
  setNextFrameOverride: (frame) => {
    nextFrameOverride = { hasValue: true, value: frame };
  },
  emitDisconnect: async () => {
    if (state !== 'previewing') return;
    activeGeneration = 0;
    frameSeq = 0;
    state = 'stopping';
    cleanupInFlight = true;
    errorText =
      'The active camera was unplugged or stopped responding. Select another camera or start preview again.';
    revision += 1;
    await emitSnapshot();
    await new Promise((r) => setTimeout(r, 15));
    cleanupInFlight = false;
    state = 'disconnected';
    activePreviewId = null;
    activeRequestId = null;
    activeDeviceLabel = null;
    revision += 1;
    await emitSnapshot();
  },
  emitRawSnapshot: async (snap) => {
    await emit('camera-check:changed', structuredClone(snap));
  },
  completeLiveStop: async () => {
    if (state !== 'starting' && state !== 'previewing') return;
    activeGeneration = 0;
    frameSeq = 0;
    state = 'stopping';
    cleanupInFlight = true;
    revision += 1;
    await emitSnapshot();
    await new Promise((r) => setTimeout(r, 15));
    cleanupInFlight = false;
    state = 'off';
    clearActiveFields(true);
    revision += 1;
    await emitSnapshot();
  },
};
