import { invoke } from '@tauri-apps/api/core';
import { listen } from '@tauri-apps/api/event';
import { desktop } from './bridge';

/**
 * Narrow main-window-only TypeScript contract and IPC bridge for optional
 * pre-call local camera preview in Settings.
 *
 * Architecture & privacy boundaries:
 * - Rust owns camera capture, OS permission prompts, device enumeration, frame
 *   bounds, watchdog lease, and hardware release. This module never calls
 *   navigator.mediaDevices.getUserMedia and has no test-only fallback.
 * - Opening Settings reads passive in-memory status only (zero hardware
 *   enumeration or OS permission prompt on mount).
 * - Frames are pull-based latest-frame reads (single in-flight call, <= 640x480,
 *   <= 64 KiB JPEG / <= 88 KiB data URL) rather than unbounded push events.
 * - `stopping` remains strictly distinct from `off` until native confirms
 *   hardware cleanup has finished.
 * - All start/select/stop/heartbeat/frame calls are scoped by immutable
 *   `(previewId, requestId)` and snapshots are guarded by `(controllerId,
 *   revision)` so delayed replies or stops from an older preview or hidden tab
 *   cannot affect a newer preview or publish frames.
 */

export const MAX_CAMERA_FRAME_WIDTH = 640;
export const MAX_CAMERA_FRAME_HEIGHT = 480;
export const MAX_CAMERA_JPEG_BYTES = 64 * 1024;
/** 23-byte "data:image/jpeg;base64," prefix + ceil(65_536 / 3) * 4 = 87_407 bytes. */
export const MAX_CAMERA_DATA_URL_BYTES = 88 * 1024;
export const CAMERA_FRAME_PULL_INTERVAL_MS = 70;
export const CAMERA_HEARTBEAT_INTERVAL_MS = 2500;

const DATA_URL_JPEG_PREFIX = 'data:image/jpeg;base64,';

export type CameraCheckState =
  | 'off'
  | 'starting'
  | 'previewing'
  | 'stopping'
  | 'denied'
  | 'missing'
  | 'busy'
  | 'disconnected'
  | 'unavailable'
  | 'error';

export interface CameraDeviceSummary {
  id: string;
  label: string;
  isDefault: boolean;
}

export interface CameraCheckSnapshot {
  revision: number;
  controllerId: number;
  previewId: string | null;
  requestId: string | null;
  state: CameraCheckState;
  devices: CameraDeviceSummary[];
  selectedDeviceId: string | null;
  activeDeviceLabel: string | null;
  mirrored: boolean;
  canStart: boolean;
  error: string | null;
}

export interface CameraCheckFrame {
  previewId: string;
  seq: number;
  width: number;
  height: number;
  mime: 'image/jpeg';
  jpegBytes: number;
  dataUrl: string;
}

export interface CameraCheckCursor {
  controllerId: number | null;
  revision: number;
}

export interface CameraCheckIdentity {
  previewId?: string | null;
  requestId?: string | null;
}

export const UNAVAILABLE_CAMERA_CHECK_SNAPSHOT: CameraCheckSnapshot = {
  revision: 0,
  controllerId: 0,
  previewId: null,
  requestId: null,
  state: 'unavailable',
  devices: [],
  selectedDeviceId: null,
  activeDeviceLabel: null,
  mirrored: true,
  canStart: false,
  error: null,
};

const VALID_STATES: readonly CameraCheckState[] = [
  'off',
  'starting',
  'previewing',
  'stopping',
  'denied',
  'missing',
  'busy',
  'disconnected',
  'unavailable',
  'error',
];

let requestCounter = 0;

/** Generates an immutable ASCII nonce matching native validation rules
 * (`[A-Za-z0-9_-]{1,64}`) for cancelling or matching an in-flight start. */
export function nextCameraRequestId(): string {
  requestCounter += 1;
  const suffix =
    typeof crypto !== 'undefined' && typeof crypto.randomUUID === 'function'
      ? crypto.randomUUID().replace(/-/g, '').slice(0, 12)
      : Date.now().toString(36);
  return `req-${requestCounter}-${suffix}`;
}

function isCameraDeviceSummary(value: unknown): value is CameraDeviceSummary {
  if (!value || typeof value !== 'object') return false;
  const v = value as Record<string, unknown>;
  return (
    typeof v.id === 'string' &&
    v.id.length > 0 &&
    typeof v.label === 'string' &&
    typeof v.isDefault === 'boolean'
  );
}

export function isCameraCheckSnapshot(
  value: unknown,
): value is CameraCheckSnapshot {
  if (!value || typeof value !== 'object') return false;
  const v = value as Record<string, unknown>;
  return (
    typeof v.revision === 'number' &&
    Number.isSafeInteger(v.revision) &&
    v.revision >= 0 &&
    typeof v.controllerId === 'number' &&
    Number.isSafeInteger(v.controllerId) &&
    v.controllerId > 0 &&
    (v.previewId === null || typeof v.previewId === 'string') &&
    (v.requestId === null || typeof v.requestId === 'string') &&
    VALID_STATES.includes(v.state as CameraCheckState) &&
    Array.isArray(v.devices) &&
    v.devices.every(isCameraDeviceSummary) &&
    (v.selectedDeviceId === null || typeof v.selectedDeviceId === 'string') &&
    (v.activeDeviceLabel === null || typeof v.activeDeviceLabel === 'string') &&
    typeof v.mirrored === 'boolean' &&
    typeof v.canStart === 'boolean' &&
    (v.error === null || typeof v.error === 'string')
  );
}

export function isCameraCheckFrame(value: unknown): value is CameraCheckFrame {
  if (!value || typeof value !== 'object') return false;
  const v = value as Record<string, unknown>;
  if (
    typeof v.previewId !== 'string' ||
    v.previewId.length === 0 ||
    typeof v.seq !== 'number' ||
    !Number.isSafeInteger(v.seq) ||
    v.seq <= 0 ||
    typeof v.width !== 'number' ||
    !Number.isSafeInteger(v.width) ||
    v.width <= 0 ||
    v.width > MAX_CAMERA_FRAME_WIDTH ||
    typeof v.height !== 'number' ||
    !Number.isSafeInteger(v.height) ||
    v.height <= 0 ||
    v.height > MAX_CAMERA_FRAME_HEIGHT ||
    v.mime !== 'image/jpeg' ||
    typeof v.jpegBytes !== 'number' ||
    !Number.isSafeInteger(v.jpegBytes) ||
    v.jpegBytes <= 0 ||
    v.jpegBytes > MAX_CAMERA_JPEG_BYTES ||
    typeof v.dataUrl !== 'string' ||
    !v.dataUrl.startsWith(DATA_URL_JPEG_PREFIX) ||
    v.dataUrl.length <= DATA_URL_JPEG_PREFIX.length ||
    v.dataUrl.length > MAX_CAMERA_DATA_URL_BYTES
  ) {
    return false;
  }
  return true;
}

/** Binds one native controller lifetime (`controllerId`) and enforces
 * non-decreasing `revision` so stale start/switch replies cannot overwrite a
 * newer stop or state transition. */
export function shouldAcceptCameraSnapshot(
  current: CameraCheckCursor,
  next: CameraCheckSnapshot,
): boolean {
  if (next.controllerId <= 0) return false;
  if (current.controllerId === null) return true;
  if (next.controllerId !== current.controllerId) return false;
  return next.revision >= current.revision;
}

/** Accepts a pulled preview frame only when the camera-check pane is visible,
 * the active snapshot is `previewing`, and the frame matches the active
 * `previewId` with a strictly newer `seq`. */
export function shouldAcceptCameraFrame(
  visible: boolean,
  snapshot: CameraCheckSnapshot,
  lastSeq: number,
  frame: CameraCheckFrame,
): boolean {
  if (!visible) return false;
  if (snapshot.state !== 'previewing') return false;
  if (!snapshot.previewId || frame.previewId !== snapshot.previewId) {
    return false;
  }
  return frame.seq > lastSeq;
}

export function cameraStateLabel(state: CameraCheckState): string {
  switch (state) {
    case 'off':
      return 'Off';
    case 'starting':
      return 'Starting…';
    case 'previewing':
      return 'Previewing locally';
    case 'stopping':
      return 'Stopping…';
    case 'denied':
      return 'Permission denied';
    case 'missing':
      return 'No camera found';
    case 'busy':
      return 'Busy';
    case 'disconnected':
      return 'Camera disconnected';
    case 'unavailable':
      return 'Not available yet';
    case 'error':
      return 'Could not start';
  }
}

// --- Narrow Tauri IPC wrappers ---

export interface CameraCheckHostRead {
  snapshot: CameraCheckSnapshot;
  backendRegistered: boolean;
}

export async function readCameraCheckSnapshot(): Promise<CameraCheckHostRead> {
  if (!desktop) {
    return {
      snapshot: UNAVAILABLE_CAMERA_CHECK_SNAPSHOT,
      backendRegistered: false,
    };
  }
  try {
    const raw = await invoke<unknown>('camera_check_snapshot');
    if (isCameraCheckSnapshot(raw)) {
      return { snapshot: raw, backendRegistered: true };
    }
  } catch {
    // Native camera-check commands not registered in this build yet.
  }
  return {
    snapshot: UNAVAILABLE_CAMERA_CHECK_SNAPSHOT,
    backendRegistered: false,
  };
}

export async function startCameraCheck(
  deviceId: string | null,
  requestId: string,
): Promise<CameraCheckSnapshot> {
  const args: Record<string, unknown> = { requestId };
  if (deviceId !== null) args.deviceId = deviceId;
  const raw = await invoke<unknown>('camera_check_start', args);
  if (!isCameraCheckSnapshot(raw)) {
    throw new Error('Unexpected camera preview status reply.');
  }
  return raw;
}

export async function selectCameraDevice(
  previewId: string,
  deviceId: string,
  requestId: string,
): Promise<CameraCheckSnapshot> {
  const raw = await invoke<unknown>('camera_check_select_device', {
    previewId,
    deviceId,
    requestId,
  });
  if (!isCameraCheckSnapshot(raw)) {
    throw new Error('Unexpected camera device switch reply.');
  }
  return raw;
}

export async function stopCameraCheck(
  identity: CameraCheckIdentity,
): Promise<CameraCheckSnapshot> {
  const args: Record<string, unknown> = {};
  if (identity.previewId) args.previewId = identity.previewId;
  if (identity.requestId) args.requestId = identity.requestId;
  if (!args.previewId && !args.requestId) {
    throw new Error('Stop requires an active previewId or requestId.');
  }
  const raw = await invoke<unknown>('camera_check_stop', args);
  if (!isCameraCheckSnapshot(raw)) {
    throw new Error('Unexpected camera stop reply.');
  }
  return raw;
}

export async function pullCameraCheckFrame(
  previewId: string,
  afterSeq: number,
): Promise<CameraCheckFrame | null> {
  const raw = await invoke<unknown>('camera_check_frame', {
    previewId,
    afterSeq,
  });
  if (raw === null || raw === undefined) return null;
  if (!isCameraCheckFrame(raw)) return null;
  return raw;
}

export async function sendCameraCheckHeartbeat(
  identity: CameraCheckIdentity,
): Promise<boolean> {
  const args: Record<string, unknown> = {};
  if (identity.previewId) args.previewId = identity.previewId;
  if (identity.requestId) args.requestId = identity.requestId;
  if (!args.previewId && !args.requestId) return false;
  const raw = await invoke<unknown>('camera_check_heartbeat', args);
  return raw === true;
}

export async function openCameraPrivacySettings(): Promise<void> {
  if (!desktop) return;
  await invoke('open_camera_settings');
}

export async function watchCameraCheckStatus(
  onSnapshot: (snapshot: CameraCheckSnapshot) => void,
): Promise<() => void> {
  if (!desktop) return () => {};
  try {
    return await listen<unknown>('camera-check:changed', (event) => {
      if (isCameraCheckSnapshot(event.payload)) {
        onSnapshot(event.payload);
      }
    });
  } catch {
    return () => {};
  }
}
