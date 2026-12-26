import type {
  CueOutcomes,
  ProcessingSnapshot,
  QuietReasonCategory,
  QuietReasonCounts,
} from './processing';
import type { Snapshot } from './types';

export const quietReasonCategories = [
  ['garbledTranscript', 'garbled transcript'],
  ['alreadyAnswered', 'already answered'],
  ['nothingActionable', 'nothing actionable'],
  ['tooEarly', 'too early'],
  ['other', 'other'],
] as const;

const quietReasonKeys = new Set<string>(
  quietReasonCategories.map(([key]) => key),
);

const counts = [
  'dispatched',
  'pending',
  'quiet',
  'shown',
  'resolved',
  'withdrawn',
  'suppressed',
  'stale',
  'cancelled',
  'errors',
  'blocked',
] as const;
const issues: Record<string, string> = {
  scopeChanged: 'The approved processing scope changed.',
  inputLimit: 'The approved input exceeded the request limit.',
  worker: 'The cue processor was unavailable.',
  authentication: 'The provider required sign-in.',
  credentials: 'Provider credentials were unavailable.',
  allowance: 'The provider allowance was unavailable.',
  unreachable: 'The provider could not be reached.',
  timedOut: 'Cue processing stopped after slow replies.',
  invalidReply: 'The reply did not pass validation.',
  misconfigured: 'The cue processor configuration was unavailable.',
  devSettings: 'The development model settings were unavailable.',
  callLimit: 'The session request limit was reached.',
  labStopped: 'The development run stopped.',
  labUnavailable: 'The development connection was unavailable.',
  keyRejected: 'The provider rejected the credential used for processing.',
  keyUnavailable: 'The processing credential was unavailable.',
  keyRateLimited: 'The provider limited requests.',
  billing: 'The provider reported a billing restriction.',
  // Only in history saved before the fixed session spend cap was removed.
  spendLimit: 'The session estimated-spend limit was reached.',
  requestLimit: 'The session request limit was reached.',
  modelUnavailable: 'The provider did not offer the chosen model.',
  otherModel:
    'The provider answered with a different model. The request may be billed.',
};

/** Allowlisted projection: malformed/unsafe counts are unknown, never zero. */
export function validatedCueOutcomes(value: unknown): CueOutcomes | null {
  if (!value || typeof value !== 'object') return null;
  const raw = value as Record<string, unknown>;
  if (typeof raw.registered !== 'boolean') return null;
  if (
    counts.some(
      (key) => !Number.isSafeInteger(raw[key]) || (raw[key] as number) < 0,
    )
  )
    return null;
  if (
    raw.lastIssue !== null &&
    (typeof raw.lastIssue !== 'string' || !Object.hasOwn(issues, raw.lastIssue))
  )
    return null;
  const result = {
    registered: raw.registered,
    lastIssue: raw.lastIssue,
  } as CueOutcomes;
  for (const key of counts) result[key] = raw[key] as number;
  const terminal =
    result.pending +
    result.quiet +
    result.shown +
    result.resolved +
    result.withdrawn +
    result.suppressed +
    result.stale +
    result.cancelled +
    result.errors;
  if (
    !Number.isSafeInteger(terminal) ||
    terminal !== result.dispatched ||
    result.pending > 1
  )
    return null;
  if (!result.registered && counts.some((key) => result[key] !== 0))
    return null;
  if (raw.quietReasons !== undefined) {
    if (
      !raw.quietReasons ||
      typeof raw.quietReasons !== 'object' ||
      Array.isArray(raw.quietReasons)
    )
      return null;
    const entries = Object.entries(raw.quietReasons as Record<string, unknown>);
    if (!result.registered && entries.length > 0) return null;
    let total = 0;
    const cleaned: QuietReasonCounts = {};
    for (const [key, value] of entries) {
      if (
        !quietReasonKeys.has(key) ||
        !Number.isSafeInteger(value) ||
        (value as number) <= 0
      )
        return null;
      total += value as number;
      if (!Number.isSafeInteger(total) || total > result.quiet) return null;
      cleaned[key as QuietReasonCategory] = value as number;
    }
    if (Object.keys(cleaned).length > 0) result.quietReasons = cleaned;
  }
  return result;
}

/** Concise fixed-category count summary for Copy diagnostics, or null when empty. */
export function formatQuietReasons(outcomes: CueOutcomes): string | null {
  const reasons = outcomes.quietReasons;
  if (!reasons) return null;
  const parts: string[] = [];
  for (const [key, label] of quietReasonCategories) {
    const count = reasons[key];
    if (typeof count === 'number' && Number.isSafeInteger(count) && count > 0)
      parts.push(`${label} ${count}`);
  }
  return parts.length > 0 ? parts.join(', ') : null;
}

/** Never attribute a different/late processing snapshot to the shown session. */
export function currentCueOutcomes(
  session: Snapshot | null,
  processing: ProcessingSnapshot | null,
): CueOutcomes | null {
  if (
    !session?.live ||
    session.simulated ||
    !session.session ||
    session.session !== processing?.session
  )
    return null;
  return validatedCueOutcomes(processing.outcomes);
}

export function cueOutcomeMessage(outcomes: CueOutcomes | null): string {
  if (!outcomes) return 'Outcome details are unavailable for this meeting.';
  if (!outcomes.registered)
    return 'No model cue processor was registered for this session.';
  if (outcomes.dispatched === 0)
    return outcomes.blocked > 0
      ? 'Processing was blocked before a cue request could be queued.'
      : 'No cue requests were queued for evaluation.';
  if (outcomes.errors > 0)
    return 'Some cue requests failed. Other outcomes are listed below.';
  if (outcomes.pending > 0)
    return 'A cue request is still awaiting an outcome.';
  if (outcomes.quiet === outcomes.dispatched)
    return 'The model chose quiet for every evaluated request.';
  if (outcomes.shown > 0) return 'The engine accepted model cues for display.';
  if (
    outcomes.suppressed + outcomes.stale + outcomes.cancelled ===
    outcomes.dispatched
  )
    return 'Requests were gated or retired without a displayed model cue.';
  return 'This session has a mix of evaluated outcomes.';
}

export function cueOutcomeIssue(outcomes: CueOutcomes): string | null {
  return outcomes.lastIssue ? issues[outcomes.lastIssue] : null;
}

export const cueOutcomeCounts = [
  ['dispatched', 'Queued for evaluation'],
  ['pending', 'Awaiting outcome'],
  ['quiet', 'Chose quiet'],
  ['shown', 'Cues accepted for display'],
  ['resolved', 'Resolved a cue'],
  ['withdrawn', 'Withdrew a cue'],
  ['suppressed', 'Gated before display'],
  ['stale', 'Outdated results'],
  ['cancelled', 'Cancelled requests'],
  ['errors', 'Failed requests'],
  ['blocked', 'Blocked before queueing'],
] as const;
