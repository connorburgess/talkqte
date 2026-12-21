import { useCallback, useEffect, useRef, useState } from 'react';
import { invoke } from '@tauri-apps/api/core';
import { listen } from '@tauri-apps/api/event';
import { desktop } from './bridge';

export const voiceProcessingFallbackStages = [
  'defaultInput',
  'component',
  'inputIo',
  'voiceProcessingProperty',
  'inputCallback',
  'initialize',
  'inputFormat',
] as const;

export type MicrophoneBackend =
  | { backend: 'voiceProcessingIO' }
  | {
      backend: 'cpal';
      fallbackStage?: (typeof voiceProcessingFallbackStages)[number];
      fallbackOsStatus?: number;
    };

/** CoreAudio transport types of the default devices, as fixed labels. */
export const deviceTransports = [
  'builtIn',
  'usb',
  'bluetooth',
  'bluetoothLe',
  'aggregate',
  'virtual',
  'pci',
  'fireWire',
  'thunderbolt',
  'hdmi',
  'displayPort',
  'airPlay',
  'avb',
  'continuityCapture',
  'unknown',
  'other',
] as const;

export interface DeviceFacts {
  transport: (typeof deviceTransports)[number] | null;
  sampleRate: number | null;
}

/**
 * The default input and output devices when the macOS microphone was opened:
 * transport types, nominal rates and whether they are one device. No names.
 */
export interface AudioRoute {
  input: DeviceFacts | null;
  output: DeviceFacts | null;
  sharedDevice: boolean | null;
}

export function isValidOsStatus(value: unknown): value is number {
  return (
    typeof value === 'number' &&
    Number.isInteger(value) &&
    value >= -2_147_483_648 &&
    value <= 2_147_483_647
  );
}

/**
 * What a kept meeting's microphone backend says about voice processing, or
 * null when it is absent or not one this build knows.
 */
export function keptMicrophoneLabel(value: unknown): string | null {
  if (!value || typeof value !== 'object') return null;
  const { backend, fallbackStage, fallbackOsStatus } = value as {
    backend?: unknown;
    fallbackStage?: unknown;
    fallbackOsStatus?: unknown;
  };
  if (backend === 'voiceProcessingIO') {
    return 'Microphone: voice processing on (VoiceProcessingIO)';
  }
  if (backend !== 'cpal') return null;
  if (fallbackStage === undefined) {
    return 'Microphone: no voice processing (CPAL)';
  }
  const stage = voiceProcessingFallbackStages.find(
    (stage) => stage === fallbackStage,
  );
  if (!stage) return null;
  if (isValidOsStatus(fallbackOsStatus)) {
    return `Microphone: voice processing failed at ${stage} (OSStatus ${fallbackOsStatus}), fell back to CPAL`;
  }
  return `Microphone: voice processing failed at ${stage}, fell back to CPAL`;
}

export interface MicrophoneSnapshot {
  revision: number;
  status: 'off' | 'starting' | 'listening' | 'stopping' | 'error';
  activity: 'quiet' | 'active';
  canStart: boolean;
  message: string | null;
  deviceName: string | null;
  currentBackend?: MicrophoneBackend | null;
  currentRoute?: AudioRoute | null;
}

export function microphoneLabel(state: MicrophoneSnapshot | null) {
  if (!desktop) return 'Available in the macOS app';
  if (!state) return 'Checking microphone status…';
  switch (state.status) {
    case 'off':
      return 'Off';
    case 'starting':
      return 'Starting…';
    case 'listening':
      return 'On';
    case 'stopping':
      return 'Stopping…';
    case 'error':
      return state.canStart ? 'Unavailable' : 'Releasing…';
  }
}

export function useMicrophone() {
  const [state, setState] = useState<MicrophoneSnapshot | null>(null);
  const [defaultDeviceName, setDefaultDeviceName] = useState<string | null>(
    null,
  );
  const [error, setError] = useState('');
  const [pendingCommand, setPendingCommand] = useState<
    'start_microphone' | 'stop_microphone' | null
  >(null);
  const pending = useRef(false);
  const refreshDefaultDevice = useCallback(async () => {
    if (!desktop) return;
    try {
      const name = await invoke<string | null>('default_input_device_name');
      setDefaultDeviceName(name ?? null);
    } catch {
      setDefaultDeviceName(null);
    }
  }, []);
  useEffect(() => {
    if (!desktop) return;
    let disposed = false;
    let stop: (() => void) | undefined;
    const receive = (incoming: MicrophoneSnapshot) => {
      if (!disposed)
        setState((previous) =>
          !previous || incoming.revision >= previous.revision
            ? incoming
            : previous,
        );
    };
    void (async () => {
      try {
        const unsubscribe = await listen<MicrophoneSnapshot>(
          'microphone:changed',
          ({ payload }) => receive(payload),
        );
        if (disposed) {
          unsubscribe();
          return;
        }
        stop = unsubscribe;
        receive(await invoke<MicrophoneSnapshot>('microphone_snapshot'));
      } catch {
        if (!disposed)
          setError(
            'Microphone status is unavailable. Stop the microphone or restart TalkQTE.',
          );
      }
    })();
    return () => {
      disposed = true;
      stop?.();
    };
  }, []);

  async function run(command: 'start_microphone' | 'stop_microphone') {
    if (!desktop || pending.current) return;
    pending.current = true;
    setPendingCommand(command);
    setError('');
    try {
      // Command acceptance does not mean capture started or teardown finished.
      // Only ordered native snapshots change the displayed microphone state.
      await invoke<void>(
        command,
        command === 'stop_microphone'
          ? { observedRevision: state?.revision ?? null }
          : undefined,
      );
    } catch (failure) {
      setError(failure instanceof Error ? failure.message : String(failure));
    } finally {
      pending.current = false;
      setPendingCommand(null);
    }
  }
  return {
    state,
    defaultDeviceName,
    refreshDefaultDevice,
    error,
    busy: pendingCommand !== null,
    stopPending: pendingCommand === 'stop_microphone',
    active: !!state && state.status !== 'off',
    start: () => run('start_microphone'),
    stop: () => run('stop_microphone'),
  };
}

export type Microphone = ReturnType<typeof useMicrophone>;
