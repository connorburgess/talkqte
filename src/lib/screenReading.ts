import { invoke } from '@tauri-apps/api/core';
import { useCallback, useEffect, useRef, useState } from 'react';
import { desktop } from './bridge';
import { settingsStatus } from './savedSettings';
import { useRecheckOnReturn } from './useRecheckOnReturn';

/** Reading the text in the meeting window, as Rust reports it. */
export interface ScreenReadingSetup {
  supported: boolean;
  /** macOS can't say whether a missing grant was refused or never asked. */
  access: 'granted' | 'notGranted';
  /** Null until the person has decided. Nothing is read before that. */
  on: boolean | null;
}

/** How it stands in the running session. Absent unless it was on at Start.
 * Never a window title, an app's name or text. */
export type ScreenReadingState =
  'looking' | 'reading' | 'unsure' | 'stopped' | 'noAccess' | 'failed';

const setupOf = (value: unknown): ScreenReadingSetup => {
  const reply = value as Partial<ScreenReadingSetup> | null;
  if (
    typeof reply?.supported !== 'boolean' ||
    (reply.access !== 'granted' && reply.access !== 'notGranted') ||
    (reply.on !== null && typeof reply.on !== 'boolean')
  )
    throw new Error('The change was not confirmed. Try again.');
  return { supported: reply.supported, access: reply.access, on: reply.on };
};

/** Off for the rest of this session; the setting stays. Not queued behind
 * other commands: it only stops something. */
export const stopScreenReading = (session: string) =>
  invoke<void>('stop_screen_reading', { session });

/** macOS's page for the permission. Asks macOS for nothing. */
export const openScreenReadingSettings = () =>
  invoke<void>('open_screen_reading_settings');

export interface ScreenReading {
  /** Null while unknown, and where it can't be known (a lab run). */
  setup: ScreenReadingSetup | null;
  /** It should be known, and could not be read. Never in a lab run, which is
   * refused on purpose. */
  unread: boolean;
  /** Reads it again. Asks macOS for nothing. */
  retry: () => void;
  /** The one call that can make macOS ask for the permission. */
  allow: () => Promise<void>;
  set: (on: boolean) => Promise<void>;
}

/** Reads the setting at launch, after a reset (`epoch`), and when the person
 * comes back from System Settings. None of these asks macOS for anything. */
export function useScreenReading(epoch: number): ScreenReading {
  const [setup, setSetup] = useState<ScreenReadingSetup | null>(null);
  const [unread, setUnread] = useState(false);
  // A reply that was overtaken by a newer request is dropped.
  const turn = useRef(0);
  const read = useCallback(() => {
    if (!desktop) return;
    const mine = ++turn.current;
    void invoke('screen_reading_status')
      .then(setupOf)
      .then(
        (next) => {
          if (mine !== turn.current) return;
          setSetup(next);
          setUnread(false);
        },
        async () => {
          const labRun = (await settingsStatus())?.saving === 'labRun';
          if (mine !== turn.current) return;
          setSetup(null);
          setUnread(!labRun);
        },
      );
  }, []);
  useEffect(read, [read, epoch]);
  const changing = useRef(false);
  useRecheckOnReturn(setup?.supported === true, () => {
    if (!changing.current) read();
  });
  const change = useCallback(
    async (command: string, args?: Record<string, unknown>) => {
      const mine = ++turn.current;
      changing.current = true;
      try {
        const next = setupOf(await invoke(command, args));
        if (mine === turn.current) {
          setSetup(next);
          setUnread(false);
        }
      } finally {
        changing.current = false;
      }
    },
    [],
  );
  const allow = useCallback(() => change('allow_screen_reading'), [change]);
  const set = useCallback(
    (on: boolean) => change('set_screen_reading', { on }),
    [change],
  );
  return { setup, unread, retry: read, allow, set };
}
