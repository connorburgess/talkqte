// Fictional meeting notes for browser tests: an in-memory stand-in for the
// Rust notes commands. It records what the notebook asked for and contacts
// nothing; the real request, checks and prompt are tested in Rust.
import type { Snapshot } from '../../src/lib/types';
import type {
  MeetingNotesDraft,
  MeetingNotesPlan,
} from '../../src/lib/meetingNotes';
import type { CueProvider } from '../../src/lib/providerKeys';
import {
  currentPreferences,
  providerName as getProviderName,
  setCuratedNotesModel,
} from './native-provider-keys';

export const commands = [
  'meeting_notes_plan',
  'write_meeting_notes',
  'cancel_meeting_notes',
  'meeting_notes_result',
  'keep_meeting_notes',
  'discard_meeting_notes',
  'meeting_notes_model',
  'set_meeting_notes_model',
];

type Publish = (value: Partial<Snapshot>) => Promise<void>;

/** Every command the notebook invoked, with its arguments. */
export const calls: { command: string; args: unknown }[] = [];
let draft: MeetingNotesDraft | null = null;
let failure: string | null = null;
let kept: string | null = null;
let hold = false;
let release: (() => void) | undefined;
let failNext: string | null = null;
let partialNext: string | null = null;
let refuseNext: string | null = null;
let failPlan: string | null = null;
/** Stands in for a changed built-in price. */
let priceVersion = 1;
/** Luna's figures for a short meeting, which would round to $0.00. */
const costs = (model: string) =>
  model === 'gpt-6-luna'
    ? { likelyMicroUsd: 1_900, worstMicroUsd: 8_600 }
    : { likelyMicroUsd: 74_000 * priceVersion, worstMicroUsd: 336_000 };
let cancelled = false;
let sentAttempts = 0;
let validationFailed = false;
let generation = 0;

function notesDestination(provider: CueProvider): string {
  switch (provider) {
    case 'openai':
      return 'the OpenAI API (US), with your own OpenAI API key, billed to your OpenAI account';
    case 'gemini':
      return 'the Gemini API (Google AI Studio), with your own Gemini API key, billed to your Google account';
    default:
      return 'the Anthropic API (US), with your own Anthropic API key, billed to your Anthropic account';
  }
}

/** Stands in for Rust's digest of exactly what would be sent. */
const fingerprint = (current: Snapshot, include: boolean, retry = false) => {
  const prefs = currentPreferences();
  return `fictional-${retry ? `retry-${generation}-` : ''}${prefs.cueProvider}-${current.transcript.length}-${prefs.effectiveNotesModel}-${priceVersion}-${include ? current.notes : ''}`;
};

const baseFictionalDraft = {
  markdown:
    "## Meeting notes\n\nWritten by a model from this meeting's transcript.\n\n### Summary\n\n- The greenhouse keys were discussed. (transcript 00:05)\n\n### Decisions\n\nNone stated.\n\n### Action items\n\n- Return the keys to the blue tin. Owner: not stated. Due: not stated. (transcript 00:05)\n\n### Open questions\n\nNone stated.\n",
  items: [
    {
      section: 'summary' as const,
      text: 'The greenhouse keys were discussed.',
      sources: [
        {
          label: 'transcript 00:05',
          segmentId: 't1-0-0',
          text: 'The fictional greenhouse keys are in the blue tin.',
        },
      ],
    },
    {
      section: 'actions' as const,
      text: 'Return the keys to the blue tin.',
      sources: [
        {
          label: 'transcript 00:05',
          segmentId: 't1-0-0',
          text: 'The fictional greenhouse keys are in the blue tin.',
        },
      ],
    },
  ],
};

/** Kept notes, for the stand-in's export preview. */
export const keptNotes = () => kept;

export async function command(
  name: string,
  args: unknown,
  publish: Publish,
  session: () => Snapshot,
) {
  calls.push({ command: name, args: structuredClone(args) });
  const current = session();
  const phase = current.meetingNotes ?? 'none';
  const prefs = currentPreferences();
  const provider = prefs.cueProvider;
  const providerName = getProviderName(provider);
  const customModel = prefs.effectiveNotesCustom;

  switch (name) {
    case 'meeting_notes_plan': {
      if (failPlan) throw failPlan;
      if (!current.live || current.status !== 'ended')
        throw 'Meeting notes can be written once a live session has ended. Nothing was sent.';
      const retry = Boolean((args as { retry?: boolean }).retry);
      if (retry && (!validationFailed || sentAttempts !== 1))
        throw 'A retry is available only after a failed validation, at most once per meeting. Nothing was sent.';
      if (retry && customModel)
        throw 'A retry cannot be bounded within the $1.00 combined estimate because a request has unknown model pricing. Nothing was sent.';
      if ((!retry && phase !== 'none') || (retry && phase !== 'failed'))
        throw 'Notes were already requested for this meeting. Each meeting gets one request. Nothing was sent.';
      const include = (args as { includeNotes: boolean }).includeNotes;
      const plan: MeetingNotesPlan = {
        transcriptLines: current.transcript.length,
        minutes: 1,
        kilobytes: 1,
        provider,
        providerName,
        model: prefs.effectiveNotesModel,
        customModel,
        ...(customModel
          ? { likelyMicroUsd: null, worstMicroUsd: null }
          : costs(prefs.effectiveNotesModel)),
        spendCapMicroUsd: customModel ? null : 1_000_000,
        destination: notesDestination(provider),
        cueSpentMicroUsd: 12_000,
        fingerprint: fingerprint(current, include, retry),
        modelNotice: prefs.notesModelNotice,
        retry,
        priorReservedMicroUsd: retry ? 336_000 : 0,
      };
      if (include)
        plan.noteLines = current.notes
          .split('\n')
          .filter((l) => l.trim()).length;
      return plan;
    }
    case 'write_meeting_notes': {
      if (refuseNext) {
        const refusal = refuseNext;
        refuseNext = null;
        throw refusal;
      }
      const {
        includeNotes,
        fingerprint: confirmed,
        retry = false,
      } = args as {
        includeNotes: boolean;
        fingerprint: string;
        retry?: boolean;
      };
      if (confirmed !== fingerprint(current, includeNotes, retry))
        throw 'What would be sent has changed since you looked (the transcript, your notes, or the notes model or its price). Review it again. Nothing was sent.';
      if (prefs.notesModelNotice)
        throw 'The meeting notes model you chose was retired. Keep the model that replaces it, or choose another in Settings. Nothing was sent.';
      const priorPhase = phase;
      generation++;
      cancelled = false;
      await publish({ meetingNotes: 'writing' });
      if (hold) {
        hold = false;
        await new Promise<void>((resolve) => (release = resolve));
      }
      if (session().session !== current.session)
        throw 'A new session has started, so these notes were not kept.';
      // Stop waiting while the key was being read: nothing is sent.
      if (cancelled) {
        await publish({ meetingNotes: priorPhase });
        throw 'Stopped before anything was sent. Nothing was sent.';
      }
      sentAttempts++;
      if (failNext) {
        validationFailed =
          failNext.includes('passed the checks') ||
          failNext.includes('failed a check');
        failure = failNext;
        failNext = null;
        await publish({ meetingNotes: 'failed' });
        throw failure;
      }
      validationFailed = false;
      failure = null;
      draft = {
        ...structuredClone(baseFictionalDraft),
        spentMicroUsd: customModel ? null : 41_000,
        providerName,
        customModel,
      };
      const example = new URLSearchParams(location.search).get('actions');
      if (example === 'none') {
        draft.items = draft.items.slice(0, 1);
        draft.markdown = draft.markdown.replace(
          /- Return the keys.*/,
          'None stated.',
        );
      } else if (example === 'several') {
        draft.items.push(
          {
            section: 'actions',
            text: 'Order seeds.',
            owner: 'Kai',
            due: 'Friday',
            sources: [
              {
                label: 'transcript 00:10',
                segmentId: 't1-0-1',
                text: 'Kai will order seeds by Friday.',
              },
            ],
          },
          {
            section: 'actions',
            text: 'Water the herbs.',
            sources: [
              {
                label: 'transcript 00:15',
                segmentId: 't1-0-2',
                text: 'We should water the herbs.',
              },
            ],
          },
        );
        draft.markdown = draft.markdown.replace(
          '### Open questions',
          '- Order seeds. Owner: Kai. Due: Friday. (transcript 00:10)\n- Water the herbs. Owner: not stated. Due: not stated. (transcript 00:15)\n\n### Open questions',
        );
      }
      if (partialNext) {
        // As Rust's checks return it: one item shortened, others left out.
        draft.notice = partialNext;
        draft.items[1].shortened = true;
        draft.markdown = draft.markdown.replace(
          'Return the keys to the blue tin.',
          'Return the keys to the blue tin. (shortened)',
        );
        partialNext = null;
      }
      await publish({ meetingNotes: 'draft' });
      return draft;
    }
    case 'cancel_meeting_notes':
      cancelled = true;
      release?.();
      return;
    case 'meeting_notes_result':
      return {
        ...(draft && phase === 'draft' ? { draft } : {}),
        ...(failure && phase === 'failed' ? { failure } : {}),
        ...(kept && phase === 'kept' ? { kept } : {}),
        ...(draft && phase === 'draft'
          ? { spentMicroUsd: draft.spentMicroUsd ?? null }
          : {}),
        providerName,
        customModel,
        retryAvailable: validationFailed && sentAttempts === 1,
      };
    case 'keep_meeting_notes':
      kept = (args as { markdown: string }).markdown;
      draft = null;
      await publish({ meetingNotes: 'kept' });
      return;
    case 'discard_meeting_notes':
      kept = null;
      draft = null;
      await publish({ meetingNotes: 'discarded' });
      return;
    case 'meeting_notes_model':
      return prefs.effectiveNotesModel;
    case 'set_meeting_notes_model': {
      return setCuratedNotesModel((args as { model: string }).model);
    }
  }
}

export const meetingNotesTest = {
  calls,
  hold: () => {
    hold = true;
  },
  release: () => release?.(),
  failNext: (text: string) => {
    failNext = text;
  },
  refuseNext: (text: string) => {
    refuseNext = text;
  },
  /** Every plan read fails with this, until it is null again. */
  failPlan: (text: string | null) => {
    failPlan = text;
  },
  changePrice: () => {
    priceVersion++;
  },
  /** The next notes come back with some items left out or shortened. */
  partialNext: (notice: string) => {
    partialNext = notice;
  },
  /** A new session: the stand-in forgets this one's notes. */
  reset: () => {
    draft = null;
    failure = null;
    kept = null;
    sentAttempts = 0;
    validationFailed = false;
    generation = 0;
  },
};

declare global {
  interface Window {
    meetingNotesTest: typeof meetingNotesTest;
  }
}
window.meetingNotesTest = meetingNotesTest;
