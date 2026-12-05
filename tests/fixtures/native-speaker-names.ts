// Authored UI replies only, not a second implementation of Rust name detection.
import type {
  Snapshot,
  SpeakerNameList,
  SpeakerNameProposal,
} from '../../src/lib/types';
let proposals: SpeakerNameProposal[] = [];
let reads = 0;
let held = false;
let release: (() => void) | undefined;
let fail = false;
let respondFail = false;
let holdResponse = false;
let releaseResponse: (() => void) | undefined;
let current: () => Snapshot;
let publish: (state: Partial<Snapshot>) => Promise<void>;
const decisions: unknown[] = [];
export function configure(get: () => Snapshot, send: typeof publish) {
  current = get;
  publish = send;
}
export async function list(session: string): Promise<SpeakerNameList> {
  reads++;
  const value = {
    session,
    revision: current().speakerNameRevision ?? 0,
    proposals: structuredClone(proposals),
  };
  if (held)
    await new Promise<void>((resolve) => {
      release = resolve;
    });
  if (fail) {
    fail = false;
    throw Error('Fictional read failed.');
  }
  return value;
}
export async function respond(args: {
  session: string;
  candidateId: string;
  accept: boolean;
  side?: boolean;
}) {
  decisions.push(args);
  if (respondFail) {
    respondFail = false;
    throw Error('Fictional stale decision.');
  }
  const state = current();
  const proposal = proposals.find((p) => p.id === args.candidateId);
  if (args.session !== state.session || !proposal || state.status !== 'running')
    throw Error('Stale fictional suggestion.');
  // Like the native side: a side applies only from a usable offer that has one.
  const sideName =
    proposal.side === 'ours'
      ? 'Teammate'
      : proposal.side === 'theirs'
        ? 'External'
        : undefined;
  if (
    args.side &&
    (!sideName || proposal.conflicted || (proposal.sharedWith ?? []).length)
  )
    throw Error('This fictional suggestion has no side.');
  const name = args.side ? sideName! : proposal.name;
  proposals = proposals.filter((p) => p.id !== args.candidateId);
  await publish({
    speakerNameRevision: (state.speakerNameRevision ?? 0) + 1,
    ...(args.accept
      ? {
          speakerNames: {
            ...state.speakerNames,
            [proposal.speakerId]: name,
          },
          transcript: state.transcript.map((line) =>
            line.speakerId === proposal.speakerId
              ? { ...line, speaker: name }
              : line,
          ),
        }
      : {}),
  });
  if (holdResponse)
    await new Promise<void>((resolve) => {
      releaseResponse = resolve;
    });
}
export function manual(speakerId: number) {
  proposals = proposals.filter((p) => p.speakerId !== speakerId);
}
declare global {
  interface Window {
    speakerNamesTest: {
      set: (value: SpeakerNameProposal[]) => Promise<void>;
      reads: () => number;
      decisions: () => unknown[];
      hold: () => void;
      release: () => void;
      failRead: () => void;
      failResponse: () => void;
      holdResponse: () => void;
      responsePending: () => boolean;
      releaseResponse: () => void;
    };
  }
}
window.speakerNamesTest = {
  set: async (value) => {
    proposals = value;
    await publish({
      speakerNameRevision: (current().speakerNameRevision ?? 0) + 1,
    });
  },
  reads: () => reads,
  decisions: () => decisions,
  hold: () => {
    held = true;
  },
  release: () => {
    held = false;
    release?.();
    release = undefined;
  },
  holdResponse: () => {
    holdResponse = true;
  },
  responsePending: () => !!releaseResponse,
  releaseResponse: () => {
    holdResponse = false;
    releaseResponse?.();
    releaseResponse = undefined;
  },
  failRead: () => {
    fail = true;
  },
  failResponse: () => {
    respondFail = true;
  },
};
