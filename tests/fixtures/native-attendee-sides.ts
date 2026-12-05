// Fictional stand-in for the native gate on calendar attendee sides (#662):
// the Settings switch, and whether attendees are held for the prepared
// meeting. Authored replies only, not a second implementation of the Rust
// matching: the test writes each proposal's side; this drops every side
// whenever the native side would hold no attendees (setting off, no
// meeting prepared, or a meeting that is not a Google Calendar event).
// No attendee name or address exists anywhere in this fixture.
import './native-direct-calendar';
import type {} from './native-speaker-names';
import type { SpeakerNameProposal } from '../../src/lib/types';

declare global {
  interface Window {
    attendeeSidesTest: {
      /** Authored proposals, as the native side would match them with
       * attendees held. */
      offer: (value: SpeakerNameProposal[]) => Promise<void>;
      enabled: () => boolean;
      /** Attendees held for the prepared meeting, and for the live session
       * (Start moves them there; a later Unselect leaves the session's). */
      held: () => { prepared: boolean; session: boolean };
      failNextWrite: () => void;
      calls: () => { cmd: string; args: Record<string, unknown> }[];
    };
  }
}

let enabled = new URLSearchParams(location.search).get('sides') !== 'off';
let prepared = false;
let session = false;
let failNextWrite = false;
let authored: SpeakerNameProposal[] = [];
const calls: { cmd: string; args: Record<string, unknown> }[] = [];

/** Mirrors `direct_event_ref` and the Google-only check before any read. */
function googleEvent(occurrenceKey: unknown): boolean {
  if (typeof occurrenceKey !== 'string' || !occurrenceKey.startsWith('direct:'))
    return false;
  try {
    const parts: unknown = JSON.parse(occurrenceKey.slice('direct:'.length));
    return (
      Array.isArray(parts) &&
      parts.length === 4 &&
      parts[0] === 'google' &&
      parts.every((part) => typeof part === 'string' && part !== '')
    );
  } catch {
    return false;
  }
}

async function republish() {
  await window.speakerNamesTest.set(
    authored.map((proposal) => {
      if (session) return structuredClone(proposal);
      const copy = structuredClone(proposal);
      delete copy.side;
      return copy;
    }),
  );
}

const internals = (
  window as unknown as {
    __TAURI_INTERNALS__: {
      invoke: (cmd: string, args?: Record<string, unknown>) => Promise<unknown>;
    };
  }
).__TAURI_INTERNALS__;
const previous = internals.invoke.bind(internals);

internals.invoke = async (cmd: string, args: Record<string, unknown> = {}) => {
  switch (cmd) {
    case 'speaker_sides_from_attendees':
      calls.push({ cmd, args: structuredClone(args) });
      return enabled;
    case 'set_speaker_sides_from_attendees': {
      calls.push({ cmd, args: structuredClone(args) });
      if (failNextWrite) {
        failNextWrite = false;
        throw 'The fictional settings file could not be written.';
      }
      enabled = args.enabled === true;
      // Turning it off drops every attendee already read.
      if (!enabled) {
        prepared = false;
        if (session) {
          session = false;
          await republish();
        }
      }
      return enabled;
    }
    case 'select_prepared_meeting': {
      const result = await previous(cmd, args);
      prepared = enabled && googleEvent(args.occurrenceKey);
      return result;
    }
    case 'unselect_prepared_meeting': {
      const result = await previous(cmd, args);
      prepared = false;
      return result;
    }
    case 'start_live_session': {
      session = prepared;
      prepared = false;
      return previous(cmd, args);
    }
    case 'stop_live_session': {
      session = false;
      return previous(cmd, args);
    }
    default:
      return previous(cmd, args);
  }
};

window.attendeeSidesTest = {
  offer: async (value) => {
    authored = structuredClone(value);
    await republish();
  },
  enabled: () => enabled,
  held: () => ({ prepared, session }),
  failNextWrite: () => {
    failNextWrite = true;
  },
  calls: () => structuredClone(calls),
};
