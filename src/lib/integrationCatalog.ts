/**
 * Shared frontend contract and pure helpers aligned with
 * `src-tauri/src/integration_catalog.rs` (PR #499 final head 2fc7520),
 * `src-tauri/src/fireflies.rs` (PR #501 final head c8df53a), and
 * `src-tauri/src/fireflies_host.rs` / `fireflies_commands.rs` (PR #503 e8a5a56).
 *
 * `backendActivated: true` on a host DTO means registered native wiring exists
 * only—never UI acceptance, automatic account activation, or model approval.
 */

export type ProviderId = 'granola' | 'fireflies';

export type SyncState =
  | 'paused'
  | 'ready'
  | 'fetching'
  | 'backoff'
  | 'reconnectRequired'
  | 'disconnected'
  | 'failed';

/** Exact camelCase mirror of `integration_catalog::Scope`. */
export interface CatalogScope {
  provider: ProviderId | string;
  accountId: string;
  /** An account-scoped API may use accountId here only when its adapter
   * explicitly documents that scope; this does not prove workspace binding. */
  workspaceId: string;
  /** Stable adapter selection, including filters and approved access breadth. */
  accessScope: string;
}

/**
 * Collision-free canonical identity key across all five identity fields:
 * `(provider, accountId, workspaceId, accessScope, sourceId)`.
 * Ensures records from multiple accounts, workspaces, or scopes with the same
 * `sourceId` never collide in multi-catalog views.
 */
export function catalogEntryKey(scope: CatalogScope, sourceId: string): string {
  return JSON.stringify([
    scope.provider,
    scope.accountId,
    scope.workspaceId,
    scope.accessScope,
    sourceId,
  ]);
}

/** Exact camelCase mirror of `integration_catalog::Component`. */
export interface CatalogComponent {
  kind: string;
  text: string;
}

/** Exact camelCase mirror of `integration_catalog::SourceRecord`. */
export interface SourceRecord {
  sourceId: string;
  title: string;
  /** Exact source ISO date or RFC3339 timestamp retaining its supplied offset.
   * Absent/null means unknown—never providerCreatedAtMs, updated or imported time. */
  meetingDate?: string | null;
  dateBasis?: string | null;
  providerCreatedAtMs?: number | null;
  providerUpdatedAtMs?: number | null;
  components: CatalogComponent[];
  /** Fixed adapter labels for missing/limited content; never server prose. */
  coverage: string[];
}

/** Exact camelCase mirror of `integration_catalog::Entry`. */
export interface CatalogEntry {
  source: SourceRecord;
  importedAtMs: number;
  fetchedAtMs: number;
  /** Monotonic local content & availability revision (u64). */
  revision: number;
  /** False when provider explicitly reported the item unavailable/withdrawn. */
  available: boolean;
  /** Optional local summary overlay; provider components remain intact. */
  localSummary?: string | null;
  /** Monotonic local summary revision (u64); increments on both edit and revert. */
  localSummaryRevision: number;
}

/** Exact camelCase mirror of `integration_catalog::Status`. */
export interface CatalogSyncStatus {
  state: SyncState;
  retainedCount: number;
  unavailableCount: number;
  lastScanAtMs?: number | null;
  nextAttemptAtMs?: number | null;
  coverage: string[];
  pagesInScan: number;
}

/** Exact PascalCase wire enum of `fireflies::Selection` (PR #503 e8a5a56). */
export type FirefliesSelection = 'OwnedMeetings' | 'AllAccessibleMeetings';

/** Exact PascalCase wire enum of `fireflies::DateWindow` (PR #503 e8a5a56). */
export type FirefliesDateWindow =
  'Last30CreationDays' | 'AllAvailableCreationDates';

/** Exact camelCase mirror of `fireflies_host::KeyState` (PR #503 e8a5a56). */
export type FirefliesKeyState = 'notSet' | 'saved' | 'rejected' | 'unreadable';

/** Exact camelCase mirror of `fireflies_host::Error` (PR #503 e8a5a56). */
export type FirefliesHostError =
  | 'busy'
  | 'cancelled'
  | 'storage'
  | 'credentialStore'
  | 'missingKey'
  | 'invalidKey'
  | 'authentication'
  | 'scopeChanged'
  | 'notConnected'
  | 'notDue'
  | 'invalidPage'
  | 'stalePage'
  | 'unavailable'
  | 'notFound'
  | 'withheld'
  | 'deleteIncomplete';

/** Exact camelCase mirror of `fireflies_commands::CatalogChanged` / host version receipt. */
export interface FirefliesVersionReceipt {
  /** Fresh 32-byte OS-random hex per native Host::open (never persisted or account-derived). */
  lifetime: string;
  /** Monotonic JS-safe revision captured atomically under the host state lock. */
  revision: number;
}

/** Exact camelCase mirror of `fireflies_host::Status`. */
export interface FirefliesHostStatus {
  /** Fresh per-controller lifetime for monotonic status ordering (absent only on older builds). */
  lifetime?: string;
  /** Monotonic JS-safe state revision captured atomically with payload (absent only on older builds). */
  revision?: number;
  /** Registered native wiring exists only; never implies accepted UI or auto-activation. */
  backendActivated: boolean;
  keyState: FirefliesKeyState;
  /** First slice supports macOS `keychain` only; other platforms return unavailable before network. */
  keyStoreKind: string;
  /** Separate from keyState: saved key on restart stays unverified until explicit reconnect. */
  credentialVerified: boolean;
  scope?: CatalogScope | null;
  accessScope?: string | null;
  autoSyncOptIn: boolean;
  status?: CatalogSyncStatus | null;
  error?: FirefliesHostError | null;
  /** Conservative cross-scope provider retry deadline (epoch ms, 0 if none). */
  retryNotBeforeMs: number;
  /** Revision of the latest Stop, Disconnect or setup. A summary read requested
   * at an older revision is retired (absent on builds without body reads). */
  bodyReadFence?: number;
  /** Kinds of local archive file the last deletion left behind (absent on
   * builds without deletion; empty after a complete deletion). */
  deleteFailures?: string[];
}

/** Exact camelCase mirror of `fireflies_host::Metadata` (metadata-only; never record bodies). */
export interface FirefliesCatalogMetadata {
  sourceId: string;
  title: string;
  meetingDate?: string | null;
  dateBasis?: string | null;
  providerCreatedAtMs?: number | null;
  providerUpdatedAtMs?: number | null;
  importedAtMs: number;
  fetchedAtMs: number;
  revision: number;
  available: boolean;
  componentKinds: string[];
  hasLocalSummary: boolean;
  localSummaryRevision: number;
  coverage: string[];
}

/** Exact camelCase mirror of `fireflies_host::Listing`. */
export interface FirefliesCatalogListing {
  lifetime?: string;
  revision?: number;
  scope: CatalogScope;
  /** Pagination snapshot required on subsequent pages; stale pages are rejected. */
  snapshot: number;
  total: number;
  lastScanAtMs?: number | null;
  entries: FirefliesCatalogMetadata[];
}

/** Only the stored summary may be read; transcript reads are not part of the contract. */
export type FirefliesBodyPart = 'summary';

/** Exact camelCase mirror of `fireflies_host::BodyReadRequest`. */
export interface FirefliesBodyReadRequest {
  /** Host lifetime the person was looking at when they confirmed the read. */
  lifetime: string;
  /** Host revision the person was looking at; Stop/Disconnect after it retires the read. */
  afterRevision: number;
  scope: CatalogScope;
  sourceId: string;
  /** Catalog entry revision shown in the listing; a newer sync refuses the read. */
  entryRevision: number;
  part: FirefliesBodyPart;
}

/** Exact camelCase mirror of `fireflies_host::SummarySection`. */
export interface FirefliesSummarySection {
  key: string;
  text: string;
}

/** Exact camelCase mirror of `fireflies_host::BodyRead`: one bounded summary read. */
export interface FirefliesBodyRead {
  lifetime: string;
  revision: number;
  sourceId: string;
  entryRevision: number;
  localSummaryRevision: number;
  part: FirefliesBodyPart;
  maxChars: number;
  providerSummaryStored: boolean;
  localSummary: string | null;
  sections: FirefliesSummarySection[];
  returnedChars: number;
  storedChars: number;
  truncated: boolean;
}

/** Exact 8-command main-window-only Fireflies IPC contract.
 * Pause is Stop (no separate stop_scan); summary reads are explicit and local;
 * transcript reads, edit and delete remain unbuilt. */
export type FirefliesHostCommands = {
  fireflies_status: undefined;
  fireflies_connect: {
    apiKey: string | null;
    selection: FirefliesSelection;
    dateWindow: FirefliesDateWindow;
  };
  fireflies_set_auto_sync: { enabled: boolean };
  fireflies_sync_now: undefined;
  fireflies_pause_sync: undefined;
  fireflies_disconnect: undefined;
  fireflies_catalog_list: {
    scope: CatalogScope;
    offset: number;
    limit: number;
    snapshot?: number | null;
  };
  fireflies_body_read: { request: FirefliesBodyReadRequest };
  fireflies_delete_local_archive: undefined;
};

/** UI view wrapper pairing a catalog entry with its owning provider and scope. */
export interface CatalogEntryView {
  provider: ProviderId;
  scope: CatalogScope;
  scopeDisplayLabel: string;
  entry: CatalogEntry;
  /** Latest provider scan time from Status.lastScanAtMs; kept strictly separate
   * from per-entry entry.fetchedAtMs so aged-out rolling-window items are never
   * mislabeled as refreshed or confirmed by a newer scan. */
  providerLastScanAtMs?: number | null;
  /** Optional UI-side indicator when a newer source revision arrived while a local edit existed. */
  providerSummaryUpdatedSinceLocalEdit?: boolean;
  /** True when populated from metadata-only IPC (`fireflies_catalog_list`), where
   * record bodies, local summary editing, and per-item deletion are not wired. */
  metadataOnly?: boolean;
  metadataComponentKinds?: string[];
  metadataHasLocalSummary?: boolean;
}

/** Explicit per-provider UI capability flags so unbuilt commands stay visibly unavailable. */
export interface ProviderUiCapabilities {
  /** False in PR #503 where pause IS Stop (no separate stop_scan command). */
  supportsSeparateStopScan?: boolean;
  /** True when the host offers `fireflies_delete_local_archive`. */
  supportsLocalDelete?: boolean;
  /** False in PR #503 where listing is metadata-only (no body/detail/edit commands). */
  supportsDetailAndEdit?: boolean;
}

/** UI view wrapper pairing provider connection metadata with backend `Status`. */
export interface IntegrationProviderSnapshot {
  provider: ProviderId;
  displayName: string;
  authKind: 'oauth_mcp' | 'api_key';
  authLabel: string;
  bindingLabel: string | null;
  /** The service's own ID for the account. Shown only in Technical details,
   * where support can need it to tell two accounts apart. */
  accountId?: string | null;
  bindingVerified: boolean;
  /** Per-provider native wiring flag; overrides top-level `backendActivated` when set
   * so one wired provider (e.g. Fireflies PR #503) never enables an unbuilt one (Granola). */
  providerActivated?: boolean;
  keyState?: FirefliesKeyState;
  keyStoreKind?: string;
  credentialVerified?: boolean;
  hostError?: FirefliesHostError | null;
  accessScope: string;
  accessScopeOptions?: { value: string; label: string; detail: string }[];
  timeWindowLabel: string;
  transcriptEntitlement: 'available' | 'planLimited' | 'unknown';
  transcriptEntitlementDetail: string;
  autoSyncOptIn: boolean;
  status: CatalogSyncStatus;
  capabilities?: ProviderUiCapabilities;
  /** Kinds of local file a deletion could not remove; shown with a retry. */
  localDeleteFailures?: string[];
  scanCounts?: {
    newlyImported: number;
    updated: number;
    unchanged: number;
  };
  rateLimitNote: string;
  manualExportNote?: string;
}

export interface DecodedComponent {
  kind: string;
  label: string;
  role:
    | 'transcript'
    | 'summary'
    | 'privateNotes'
    | 'speakers'
    | 'meetingInfo'
    | 'other';
  /** Validated display text, or null if structured JSON failed validation. */
  displayText: string | null;
  structured: boolean;
  validated: boolean;
  lineCount?: number;
  charCount: number;
  validationError?: string;
}

export interface MeetingDateDisplay {
  known: boolean;
  /** Primary display text (ISO string with offset when known, or explicit unknown copy). */
  primaryLabel: string;
  /** YYYY-MM-DD prefix strictly from known `meetingDate` for date-range filtering; null when unknown. */
  isoDateOnly: string | null;
  basisLabel: string | null;
}

export interface ResolvedSummaryState {
  activeKind: 'localEdited' | 'providerOriginal' | 'none';
  activeText: string;
  providerOriginalText: string | null;
  providerOriginalStructured: boolean;
  sourceRevision: number;
  localSummaryRevision: number;
}

export type RegenerationEligibility =
  | {
      eligible: true;
      transcriptLineCount: number;
      transcriptCharCount: number;
    }
  | {
      eligible: false;
      reason:
        | 'unavailableEntry'
        | 'planLimited'
        | 'missingTranscript'
        | 'unvalidatedTranscript';
      message: string;
    };

export interface CatalogLibraryFilter {
  query: string;
  provider: 'all' | ProviderId;
  transcript:
    'all' | 'hasTranscript' | 'missingTranscript' | 'unconfirmedRetained';
  availability: 'all' | 'available' | 'unavailable';
  fromDate: string;
  toDate: string;
  includeUnknownDates: boolean;
}

export type SummaryEditResult =
  | { ok: true; entry: CatalogEntry }
  | { ok: false; error: 'conflict' | 'empty'; message: string };

/** What each fixed limit means, in words. Settings → Integrations and Meetings
 * → Imported context show only these; the codes stay in the archive. */
const COVERAGE_LABELS: Record<string, string> = {
  // Shared catalog codes (integration_catalog.rs)
  retainedComponentsNotConfirmed:
    'Previously imported component bytes were preserved after an omitted or empty/placeholder provider response; not freshly confirmed.',
  olderOrUnknownRevision:
    'At least one meeting came back older than the copy stored here, or with no date of change, so the stored copy was kept.',
  scanIncomplete:
    'No scan has finished yet, or the latest one has not, so meetings can be missing.',
  // Granola coverage codes
  basicPlan30DayWindow:
    'Granola Basic returns personal and public notes from the last 30 days only.',
  transcriptPlanLimited:
    'Full transcripts need a paid Granola plan. A summary or notes are never labeled as a transcript.',
  workspaceBindingUnverified:
    'TalkQTE cannot yet confirm which Granola workspace it would read from.',
  // Fireflies adapter codes (fireflies.rs)
  accountScoped:
    'Only what your own Fireflies account can see is read. With “All you can access”, that can include meetings other people own.',
  noWorkspaceBinding:
    'TalkQTE gets no team or workspace from Fireflies, so the copy belongs to the account your key is for.',
  offsetScanNotSnapshot:
    'Meetings are read ten at a time. If the list at Fireflies changes during a scan, the scan can miss one.',
  accessibleHistoryOnly:
    'Only meetings Fireflies returns are included. That may not be your full history.',
  providerCreationDateNotMeetingDate:
    'Fireflies gives the date the transcript was created, not when the meeting was. The meeting’s own date and time zone stay unknown.',
  last30TranscriptCreationDaysNotMeetingDays:
    'Covers transcripts created in the last 30 days, not meetings held in them: an old recording uploaded recently counts. Meetings already stored stay.',
  allAvailableCreationDatesRequested:
    'Asks for transcripts from every creation date, not only the last 30 days.',
  noDeletionFeed:
    'Fireflies does not tell TalkQTE that a meeting was deleted there, so the copy stored here stays.',
  appOutputsAndCustomSummarySectionsNotImported:
    'AI App outputs and custom summary sections are not imported.',
  mediaNotImported: 'Audio and video files are not imported.',
  liveRecordsDeferred:
    'A meeting Fireflies marks as live is left out until a later scan finds it finished.',
};

export function describeCoverageCode(code: string): string {
  return (
    COVERAGE_LABELS[code] ??
    'Another limit applies that this version of TalkQTE cannot describe.'
  );
}

export function describeSyncState(state: SyncState): {
  label: string;
  tone: 'neutral' | 'amber' | 'danger';
} {
  switch (state) {
    case 'ready':
      return { label: 'Ready', tone: 'amber' };
    case 'fetching':
      return { label: 'Fetching', tone: 'amber' };
    case 'backoff':
      return { label: 'Backoff · Rate limited', tone: 'amber' };
    case 'paused':
      return { label: 'Paused', tone: 'neutral' };
    case 'disconnected':
      return { label: 'Disconnected', tone: 'neutral' };
    case 'reconnectRequired':
      return { label: 'Reconnect required', tone: 'danger' };
    case 'failed':
      return { label: 'Failed', tone: 'danger' };
  }
}

export function formatUtcTimestamp(ms: number | null | undefined): string {
  if (ms === null || ms === undefined || !Number.isFinite(ms)) {
    return 'Not provided';
  }
  const date = new Date(ms);
  if (Number.isNaN(date.getTime())) return 'Not provided';
  return date.toISOString().replace('T', ' ').slice(0, 16) + ' UTC';
}

/**
 * Formats a SourceRecord's meeting date strictly from `meetingDate` + `dateBasis`.
 * Never substitutes `providerCreatedAtMs`, `providerUpdatedAtMs`, or local import time.
 */
export function describeMeetingDate(source: SourceRecord): MeetingDateDisplay {
  const raw = source.meetingDate?.trim() ?? '';
  if (!raw) {
    return {
      known: false,
      primaryLabel: 'Unknown meeting date (timezone unknown)',
      isoDateOnly: null,
      basisLabel: null,
    };
  }
  const dateMatch = /^(\d{4}-\d{2}-\d{2})/.exec(raw);
  const isoDateOnly = dateMatch ? dateMatch[1] : null;
  const formatted = raw.includes('T')
    ? raw.replace('T', ' · ').replace(/:00([+-]\d{2}:\d{2}|Z)$/, ' $1')
    : raw;
  return {
    known: true,
    primaryLabel: formatted,
    isoDateOnly,
    basisLabel: source.dateBasis?.trim() || null,
  };
}

/**
 * Decodes and validates a catalog component.
 * Structured Fireflies `*Json` components are explicitly parsed and validated
 * rather than being rendered blindly as plain-text transcripts.
 */
export function decodeComponent(component: CatalogComponent): DecodedComponent {
  const { kind, text } = component;

  if (kind === 'transcript') {
    const trimmed = text.trim();
    const lines = trimmed ? trimmed.split(/\r?\n/).filter((l) => l.trim()) : [];
    return {
      kind,
      label: 'Full transcript',
      role: 'transcript',
      displayText: trimmed || null,
      structured: false,
      validated: trimmed.length > 0,
      lineCount: lines.length,
      charCount: trimmed.length,
      validationError:
        trimmed.length === 0 ? 'Transcript text is empty.' : undefined,
    };
  }

  if (kind === 'transcriptJson') {
    try {
      const parsed = JSON.parse(text) as unknown;
      if (!Array.isArray(parsed)) {
        return {
          kind,
          label: 'Full transcript (structured)',
          role: 'transcript',
          displayText: null,
          structured: true,
          validated: false,
          charCount: text.length,
          validationError:
            'Structured Fireflies transcript JSON is not a valid sentence array.',
        };
      }
      const lines: string[] = [];
      for (const item of parsed) {
        if (!item || typeof item !== 'object') continue;
        const row = item as Record<string, unknown>;
        const spoken =
          typeof row.text === 'string'
            ? row.text.trim()
            : typeof row.raw_text === 'string'
              ? row.raw_text.trim()
              : '';
        if (!spoken) continue;
        const speaker =
          typeof row.speaker_name === 'string' && row.speaker_name.trim()
            ? row.speaker_name.trim()
            : typeof row.speaker === 'string' && row.speaker.trim()
              ? row.speaker.trim()
              : 'Speaker';
        const time =
          typeof row.start_time === 'number' && Number.isFinite(row.start_time)
            ? `[${Math.floor(row.start_time / 60)}:${String(Math.floor(row.start_time % 60)).padStart(2, '0')}] `
            : '';
        lines.push(`${time}${speaker}: ${spoken}`);
      }
      if (lines.length === 0) {
        return {
          kind,
          label: 'Full transcript (structured)',
          role: 'transcript',
          displayText: null,
          structured: true,
          validated: false,
          lineCount: 0,
          charCount: text.length,
          validationError:
            'Structured Fireflies transcript contains no spoken sentences.',
        };
      }
      const joined = lines.join('\n');
      return {
        kind,
        label: 'Full transcript (decoded)',
        role: 'transcript',
        displayText: joined,
        structured: true,
        validated: true,
        lineCount: lines.length,
        charCount: joined.length,
      };
    } catch {
      return {
        kind,
        label: 'Full transcript (structured)',
        role: 'transcript',
        displayText: null,
        structured: true,
        validated: false,
        charCount: text.length,
        validationError:
          'Structured Fireflies transcript JSON could not be decoded.',
      };
    }
  }

  if (kind === 'summary') {
    const trimmed = text.trim();
    return {
      kind,
      label: 'Summary',
      role: 'summary',
      displayText: trimmed || null,
      structured: false,
      validated: trimmed.length > 0,
      charCount: trimmed.length,
    };
  }

  if (kind === 'summaryJson') {
    try {
      const parsed = JSON.parse(text) as Record<string, unknown>;
      if (!parsed || typeof parsed !== 'object' || Array.isArray(parsed)) {
        throw new Error('not-object');
      }
      const sections: string[] = [];
      for (const [key, label] of [
        ['overview', 'Overview'],
        ['short_summary', 'Short summary'],
        ['notes', 'Notes'],
        ['action_items', 'Action items'],
        ['keywords', 'Keywords'],
      ] as const) {
        const value = parsed[key];
        if (typeof value === 'string' && value.trim()) {
          sections.push(`${label}: ${value.trim()}`);
        } else if (Array.isArray(value)) {
          const items = value
            .filter(
              (v): v is string => typeof v === 'string' && v.trim().length > 0,
            )
            .map((v) => v.trim());
          if (items.length) sections.push(`${label}: ${items.join(', ')}`);
        }
      }
      const joined = sections.join('\n');
      return {
        kind,
        label: 'Summary (decoded)',
        role: 'summary',
        displayText: joined || null,
        structured: true,
        validated: joined.length > 0,
        charCount: joined.length,
        validationError:
          joined.length === 0 ? 'No readable summary fields found.' : undefined,
      };
    } catch {
      return {
        kind,
        label: 'Summary (structured)',
        role: 'summary',
        displayText: null,
        structured: true,
        validated: false,
        charCount: text.length,
        validationError: 'Structured summary JSON could not be decoded.',
      };
    }
  }

  if (kind === 'privateNotes' || kind === 'private_notes') {
    const trimmed = text.trim();
    return {
      kind,
      label: 'Private notes',
      role: 'privateNotes',
      displayText: trimmed || null,
      structured: false,
      validated: trimmed.length > 0,
      charCount: trimmed.length,
    };
  }

  if (kind === 'speakersJson') {
    try {
      const parsed = JSON.parse(text) as unknown;
      if (!Array.isArray(parsed)) throw new Error('not-array');
      const names = parsed
        .map((item) =>
          typeof item === 'string'
            ? item.trim()
            : item &&
                typeof item === 'object' &&
                typeof (item as Record<string, unknown>).name === 'string'
              ? ((item as Record<string, unknown>).name as string).trim()
              : '',
        )
        .filter(Boolean);
      const joined = names.join(', ');
      return {
        kind,
        label: `Speakers (${names.length})`,
        role: 'speakers',
        displayText: joined || null,
        structured: true,
        validated: names.length > 0,
        charCount: joined.length,
      };
    } catch {
      return {
        kind,
        label: 'Speakers (structured)',
        role: 'speakers',
        displayText: null,
        structured: true,
        validated: false,
        charCount: text.length,
        validationError: 'Structured speakers JSON could not be decoded.',
      };
    }
  }

  if (kind === 'meetingInfoJson') {
    try {
      const parsed = JSON.parse(text) as Record<string, unknown>;
      if (!parsed || typeof parsed !== 'object' || Array.isArray(parsed)) {
        throw new Error('not-object');
      }
      const pairs = Object.entries(parsed)
        .filter(
          ([, v]) => v !== null && v !== undefined && String(v).trim() !== '',
        )
        .map(([k, v]) => `${k}: ${String(v)}`);
      const joined = pairs.join(' · ');
      return {
        kind,
        label: 'Meeting info',
        role: 'meetingInfo',
        displayText: joined || null,
        structured: true,
        validated: pairs.length > 0,
        charCount: joined.length,
      };
    } catch {
      return {
        kind,
        label: 'Meeting info (structured)',
        role: 'meetingInfo',
        displayText: null,
        structured: true,
        validated: false,
        charCount: text.length,
        validationError: 'Structured meeting info JSON could not be decoded.',
      };
    }
  }

  const trimmed = text.trim();
  return {
    kind,
    label: kind === 'providerDateString' ? 'Provider date string' : kind,
    role: 'other',
    displayText: trimmed || null,
    structured: kind.endsWith('Json'),
    validated: trimmed.length > 0,
    charCount: trimmed.length,
  };
}

export function decodeEntryComponents(entry: CatalogEntry): DecodedComponent[] {
  return entry.source.components.map(decodeComponent);
}

/** Resolves the active summary (local overlay vs immutable provider original). */
export function resolveSummaryState(entry: CatalogEntry): ResolvedSummaryState {
  const decoded = decodeEntryComponents(entry);
  const providerSummary = decoded.find(
    (c) => c.role === 'summary' && c.validated,
  );
  const providerOriginalText = providerSummary?.displayText ?? null;
  const local = entry.localSummary?.trim() ?? '';

  if (local) {
    return {
      activeKind: 'localEdited',
      activeText: local,
      providerOriginalText,
      providerOriginalStructured: providerSummary?.structured ?? false,
      sourceRevision: entry.revision,
      localSummaryRevision: entry.localSummaryRevision,
    };
  }
  if (providerOriginalText) {
    return {
      activeKind: 'providerOriginal',
      activeText: providerOriginalText,
      providerOriginalText,
      providerOriginalStructured: providerSummary?.structured ?? false,
      sourceRevision: entry.revision,
      localSummaryRevision: entry.localSummaryRevision,
    };
  }
  return {
    activeKind: 'none',
    activeText: '',
    providerOriginalText: null,
    providerOriginalStructured: false,
    sourceRevision: entry.revision,
    localSummaryRevision: entry.localSummaryRevision,
  };
}

/**
 * Exact mirror of `Catalog::edit_summary(id, source_revision, local_revision, Some(text))`.
 * Compares BOTH expected source revision and local summary revision.
 */
export function editEntryLocalSummary(
  entry: CatalogEntry,
  expectedSourceRevision: number,
  expectedLocalSummaryRevision: number,
  nextText: string,
): SummaryEditResult {
  const trimmed = nextText.trim();
  if (!trimmed) {
    return {
      ok: false,
      error: 'empty',
      message:
        'Summary text cannot be empty. Use Revert to provider original to clear your local edit.',
    };
  }
  if (
    entry.revision !== expectedSourceRevision ||
    entry.localSummaryRevision !== expectedLocalSummaryRevision
  ) {
    return {
      ok: false,
      error: 'conflict',
      message:
        'This meeting or its local summary changed before your save completed. Review the latest revisions and save again so no edits are overwritten.',
    };
  }
  return {
    ok: true,
    entry: {
      ...entry,
      localSummary: trimmed,
      localSummaryRevision: entry.localSummaryRevision + 1,
    },
  };
}

/**
 * Exact mirror of `Catalog::edit_summary(id, source_revision, local_revision, None)`.
 * Clears the local overlay while incrementing `localSummaryRevision`.
 */
export function revertEntryLocalSummary(
  entry: CatalogEntry,
  expectedSourceRevision: number,
  expectedLocalSummaryRevision: number,
): SummaryEditResult {
  if (
    entry.revision !== expectedSourceRevision ||
    entry.localSummaryRevision !== expectedLocalSummaryRevision
  ) {
    return {
      ok: false,
      error: 'conflict',
      message:
        'This meeting or its local summary changed before revert completed. Review the latest revisions and try again.',
    };
  }
  return {
    ok: true,
    entry: {
      ...entry,
      localSummary: null,
      localSummaryRevision: entry.localSummaryRevision + 1,
    },
  };
}

/**
 * Determines whether a canonical entry has a valid stored Full Transcript
 * eligible for future transcript-grounded summary regeneration.
 * Never pretends a summary-only record has a full transcript.
 */
export function evaluateRegenerationEligibility(
  entry: CatalogEntry,
): RegenerationEligibility {
  if (!entry.available) {
    return {
      eligible: false,
      reason: 'unavailableEntry',
      message:
        'Provider reported this record unavailable. Retained locally for reference only; ineligible for regeneration or cues.',
    };
  }
  const decoded = decodeEntryComponents(entry);
  const transcript = decoded.find((c) => c.role === 'transcript');
  if (!transcript) {
    const planLimited = entry.source.coverage.includes('transcriptPlanLimited');
    return {
      eligible: false,
      reason: planLimited ? 'planLimited' : 'missingTranscript',
      message: planLimited
        ? 'No full transcript stored (plan-limited). TalkQTE never regenerates a summary from a summary alone.'
        : 'No full transcript is stored for this meeting. Summary-only records cannot be regenerated as transcript-grounded summaries.',
    };
  }
  if (!transcript.validated || !transcript.displayText) {
    return {
      eligible: false,
      reason: 'unvalidatedTranscript',
      message:
        transcript.validationError ??
        'Stored transcript component could not be decoded or validated.',
    };
  }
  return {
    eligible: true,
    transcriptLineCount: transcript.lineCount ?? 1,
    transcriptCharCount: transcript.charCount,
  };
}

/**
 * Filters canonical catalog entries strictly honoring:
 * - One canonical row per entry (never duplicates summary & transcript)
 * - Source meeting date range filtering ONLY against known `meetingDate`
 *   (never substituting `providerCreatedAtMs`)
 * - Explicit `includeUnknownDates` control
 */
export function filterCatalogEntries(
  items: CatalogEntryView[],
  filter: CatalogLibraryFilter,
): CatalogEntryView[] {
  const q = filter.query.trim().toLowerCase();
  return items.filter((item) => {
    const { entry, provider } = item;
    if (filter.provider !== 'all' && provider !== filter.provider) return false;

    if (filter.availability === 'available' && !entry.available) return false;
    if (filter.availability === 'unavailable' && entry.available) return false;

    const decoded = decodeEntryComponents(entry);
    const hasValidTranscript = item.metadataOnly
      ? (item.metadataComponentKinds ?? []).some(
          (k) => k === 'transcript' || k === 'transcriptJson',
        )
      : decoded.some((c) => c.role === 'transcript' && c.validated);
    const hasUnconfirmedRetained = entry.source.coverage.includes(
      'retainedComponentsNotConfirmed',
    );
    if (filter.transcript === 'hasTranscript' && !hasValidTranscript) {
      return false;
    }
    if (filter.transcript === 'missingTranscript' && hasValidTranscript) {
      return false;
    }
    if (
      filter.transcript === 'unconfirmedRetained' &&
      !hasUnconfirmedRetained
    ) {
      return false;
    }

    const meetingDate = describeMeetingDate(entry.source);
    if (!meetingDate.known) {
      if (!filter.includeUnknownDates) return false;
    } else if (meetingDate.isoDateOnly) {
      if (filter.fromDate && meetingDate.isoDateOnly < filter.fromDate) {
        return false;
      }
      if (filter.toDate && meetingDate.isoDateOnly > filter.toDate) {
        return false;
      }
    }

    if (q) {
      const haystackParts = [
        entry.source.title,
        entry.localSummary ?? '',
        ...decoded.map((c) => c.displayText ?? ''),
      ];
      const matches = haystackParts.some((part) =>
        part.toLowerCase().includes(q),
      );
      if (!matches) return false;
    }

    return true;
  });
}

/**
 * Maps PR #503 (`e8a5a56`) `fireflies_host::Status` to `IntegrationProviderSnapshot`.
 * Preserves the exact 7-command bounded slice:
 * - Pause is Stop (`supportsSeparateStopScan: false`)
 * - Local archive deletion when the host reports `deleteFailures`; no detail/edit commands (`supportsDetailAndEdit: false`)
 * - `credentialVerified` kept distinct from `keyState === 'saved'` (restart stays paused with zero key reads)
 * - Cross-scope `retryNotBeforeMs` conservatively merged into `nextAttemptAtMs`
 */
export function firefliesHostStatusToProviderSnapshot(
  host: FirefliesHostStatus,
): IntegrationProviderSnapshot {
  const accessScope =
    host.accessScope ??
    host.scope?.accessScope ??
    'ownedMeetings:last30CreationDays';
  const catalogStatus: CatalogSyncStatus = host.status ?? {
    state: host.credentialVerified
      ? 'paused'
      : host.keyState === 'saved'
        ? 'paused'
        : 'disconnected',
    retainedCount: 0,
    unavailableCount: 0,
    lastScanAtMs: null,
    nextAttemptAtMs: host.retryNotBeforeMs > 0 ? host.retryNotBeforeMs : null,
    coverage: [],
    pagesInScan: 0,
  };
  const mergedRetry = Math.max(
    host.retryNotBeforeMs || 0,
    catalogStatus.nextAttemptAtMs ?? 0,
  );
  const isLast30 = accessScope.includes('last30CreationDays');
  return {
    provider: 'fireflies',
    displayName: 'Fireflies',
    authKind: 'api_key',
    authLabel:
      host.keyStoreKind === 'keychain'
        ? 'GraphQL API key · macOS Keychain'
        : 'GraphQL API key',
    bindingLabel: host.credentialVerified
      ? 'Connected'
      : host.keyState === 'saved'
        ? 'Key saved, not checked'
        : null,
    accountId: host.scope?.accountId ?? null,
    bindingVerified: host.credentialVerified,
    providerActivated: host.backendActivated,
    keyState: host.keyState,
    keyStoreKind: host.keyStoreKind,
    credentialVerified: host.credentialVerified,
    hostError: host.error ?? null,
    accessScope,
    accessScopeOptions: [
      {
        value: 'ownedMeetings:last30CreationDays',
        label: 'Meetings you own · last 30 days',
        detail:
          'Scans your owned Fireflies records created in the last 30 days (not meeting dates; old uploads can qualify).',
      },
      {
        value: 'allAccessibleMeetings:last30CreationDays',
        label: 'All you can access · last 30 days',
        detail:
          'Scans all account-visible records created in the last 30 days; never implies team-wide access.',
      },
      {
        value: 'ownedMeetings:allAvailableCreationDates',
        label: 'Meetings you own · all dates',
        detail:
          'Scans all accessible owned Fireflies records without a 30-day creation cutoff.',
      },
      {
        value: 'allAccessibleMeetings:allAvailableCreationDates',
        label: 'All you can access · all dates',
        detail:
          'Scans all meetings visible to this account API view; never implies team-wide access.',
      },
    ],
    timeWindowLabel: isLast30
      ? 'Records created in last 30 days (creation dates, not meeting dates)'
      : 'All available creation dates (creation dates, not meeting dates)',
    transcriptEntitlement: 'available',
    transcriptEntitlementDetail:
      'Transcripts, speakers, summaries and meeting details are stored on this computer. The list shows meeting details only; private notes, AI App outputs, custom summaries and media are not imported.',
    autoSyncOptIn: host.autoSyncOptIn,
    status: {
      ...catalogStatus,
      nextAttemptAtMs: mergedRetry > 0 ? mergedRetry : null,
    },
    capabilities: {
      supportsSeparateStopScan: false,
      supportsLocalDelete: Array.isArray(host.deleteFailures),
      supportsDetailAndEdit: false,
    },
    localDeleteFailures: host.deleteFailures ?? [],
    rateLimitNote:
      'Fireflies allows 30 requests a minute and 500 a day on Free, 60 and 5,000 on Pro, and pooled limits on Business and Enterprise. When Fireflies asks TalkQTE to wait, it waits, even across a restart.',
  };
}

/**
 * Maps PR #503 (`e8a5a56`) metadata-only `fireflies_catalog_list` output into
 * `CatalogEntryView[]` without fabricating bodies.
 */
export function firefliesListingToEntryViews(
  listing: FirefliesCatalogListing,
): CatalogEntryView[] {
  const scopeLabel = listing.scope.accessScope.startsWith(
    'allAccessibleMeetings',
  )
    ? 'Fireflies · all meetings you can access'
    : 'Fireflies · meetings you own';
  return listing.entries.map((meta) => ({
    provider: 'fireflies',
    scope: listing.scope,
    scopeDisplayLabel: scopeLabel,
    providerLastScanAtMs: listing.lastScanAtMs ?? null,
    metadataOnly: true,
    metadataComponentKinds: meta.componentKinds,
    metadataHasLocalSummary: meta.hasLocalSummary,
    entry: {
      source: {
        sourceId: meta.sourceId,
        title: meta.title,
        meetingDate: meta.meetingDate ?? null,
        dateBasis: meta.dateBasis ?? null,
        providerCreatedAtMs: meta.providerCreatedAtMs ?? null,
        providerUpdatedAtMs: meta.providerUpdatedAtMs ?? null,
        components: [],
        coverage: meta.coverage,
      },
      importedAtMs: meta.importedAtMs,
      fetchedAtMs: meta.fetchedAtMs,
      revision: meta.revision,
      available: meta.available,
      localSummary: null,
      localSummaryRevision: meta.localSummaryRevision,
    },
  }));
}

/**
 * Fictional dataset for isolated UI/accessibility browser tests and design verification.
 * Never mounted as live user data in the desktop application.
 */
export function createFictionalIntegrationFixtures(): {
  providers: IntegrationProviderSnapshot[];
  entries: CatalogEntryView[];
} {
  const granolaScope: CatalogScope = {
    provider: 'granola',
    accountId: 'acct_harbor_01',
    workspaceId: 'ws_harbor_studio',
    accessScope: 'workspace:last30Days',
  };
  const firefliesScope: CatalogScope = {
    provider: 'fireflies',
    accountId: 'user_harbor_04',
    workspaceId: 'user_harbor_04',
    accessScope: 'ownedMeetings:last30CreationDays',
  };

  const providers: IntegrationProviderSnapshot[] = [
    {
      provider: 'granola',
      displayName: 'Granola',
      authKind: 'oauth_mcp',
      authLabel: 'OAuth 2.0 · MCP',
      bindingLabel: 'Harbor Studio (verified workspace)',
      bindingVerified: true,
      accessScope: granolaScope.accessScope,
      timeWindowLabel: 'Last 30 days (default initial window)',
      transcriptEntitlement: 'planLimited',
      transcriptEntitlementDetail:
        'Granola Basic MCP excludes transcript tools (notes & summaries only); paid plans may include full transcripts and wider history.',
      autoSyncOptIn: true,
      status: {
        state: 'ready',
        retainedCount: 2,
        unavailableCount: 0,
        lastScanAtMs: Date.UTC(2026, 10, 28, 18, 10),
        nextAttemptAtMs: Date.UTC(2026, 10, 28, 18, 15),
        coverage: ['basicPlan30DayWindow', 'transcriptPlanLimited'],
        pagesInScan: 1,
      },
      scanCounts: { newlyImported: 1, updated: 1, unchanged: 0 },
      rateLimitNote:
        'Granola MCP averages ~100 requests/min across tools, shared with other connected clients.',
      manualExportNote:
        'Official Granola manual CSV export covers your own summarized non-deleted notes and transcripts across full history even on Basic (>30 days; emailed within hours, 24h link, 1 export/24h). TalkQTE CSV importer is Designed, not built and cannot yet claim deduplication against MCP sync.',
    },
    {
      provider: 'fireflies',
      displayName: 'Fireflies',
      authKind: 'api_key',
      authLabel: 'GraphQL API key',
      bindingLabel: 'Connected',
      accountId: firefliesScope.accountId,
      bindingVerified: true,
      accessScope: firefliesScope.accessScope,
      accessScopeOptions: [
        {
          value: 'ownedMeetings:last30CreationDays',
          label: 'Meetings you own · last 30 days',
          detail:
            'Scans your owned Fireflies records created in the last 30 days (not meeting dates; old uploads can qualify).',
        },
        {
          value: 'allAccessibleMeetings:last30CreationDays',
          label: 'All you can access · last 30 days',
          detail:
            'Scans all account-visible records created in the last 30 days; never implies team-wide access.',
        },
        {
          value: 'ownedMeetings:allAvailableCreationDates',
          label: 'Meetings you own · all dates',
          detail:
            'Scans all accessible owned Fireflies records without a 30-day creation cutoff.',
        },
        {
          value: 'allAccessibleMeetings:allAvailableCreationDates',
          label: 'All you can access · all dates',
          detail:
            'Scans all meetings visible to this account API view; never implies team-wide access.',
        },
      ],
      timeWindowLabel:
        'Records created in last 30 days (creation dates, not meeting dates)',
      transcriptEntitlement: 'available',
      transcriptEntitlementDetail:
        'Full structured transcript sentences, speakers, summary fields, and meeting info; no privateNotes field; AI App outputs, custom summary sections, and media omitted in first slice.',
      autoSyncOptIn: true,
      status: {
        state: 'backoff',
        retainedCount: 2,
        unavailableCount: 1,
        lastScanAtMs: Date.UTC(2026, 10, 28, 18, 14),
        nextAttemptAtMs: Date.UTC(2026, 10, 30, 0, 0),
        coverage: [
          'accountScoped',
          'noWorkspaceBinding',
          'offsetScanNotSnapshot',
          'accessibleHistoryOnly',
          'providerCreationDateNotMeetingDate',
          'last30TranscriptCreationDaysNotMeetingDays',
          'noDeletionFeed',
          'appOutputsAndCustomSummarySectionsNotImported',
          'mediaNotImported',
          'liveRecordsDeferred',
        ],
        pagesInScan: 2,
      },
      scanCounts: { newlyImported: 2, updated: 0, unchanged: 0 },
      rateLimitNote:
        'Fireflies limits: Free 30/min & 500/day; Pro 60/min & 5,000/day; Business/Enterprise pooled. Retry-After is honored unchanged, including daily waits.',
    },
  ];

  const entries: CatalogEntryView[] = [
    {
      provider: 'granola',
      scope: granolaScope,
      scopeDisplayLabel: 'Granola · Harbor Studio',
      providerSummaryUpdatedSinceLocalEdit: true,
      entry: {
        source: {
          sourceId: 'grn_harbor_q4_01',
          title: 'Northwind Harbor Q4 launch sync',
          meetingDate: '2026-11-18T14:00:00-08:00',
          dateBasis: 'meeting_at',
          providerCreatedAtMs: Date.UTC(2026, 10, 18, 22, 2),
          providerUpdatedAtMs: Date.UTC(2026, 10, 18, 23, 19),
          components: [
            {
              kind: 'transcript',
              text: '[03:14] Maya: Legal confirmed harbor permit review needs two business days.\n[04:02] Jordan: So draft signage copy has to land Wednesday morning to hold Friday.\n[11:28] Jordan: I will also verify the backup ferry courier cutoff.',
            },
            {
              kind: 'summary',
              text: 'Team aligned on Q4 launch milestones for Northwind Harbor. Legal requires two business days for signage copy review. Maya will share draft copy by Wednesday morning; Jordan will verify printer cutoff times.',
            },
            {
              kind: 'privateNotes',
              text: 'Check Wednesday draft handoff with Maya so legal gets the full two-day review window before Friday lock.',
            },
          ],
          coverage: [],
        },
        importedAtMs: Date.UTC(2026, 10, 18, 23, 25),
        fetchedAtMs: Date.UTC(2026, 10, 28, 18, 10),
        revision: 3,
        available: true,
        localSummary:
          'Northwind Harbor Q4 launch: Legal needs 2 full business days for permit review. Maya delivers draft Wednesday 9am so Friday lock holds.',
        localSummaryRevision: 2,
      },
    },
    {
      provider: 'granola',
      scope: granolaScope,
      scopeDisplayLabel: 'Granola · Harbor Studio',
      entry: {
        source: {
          sourceId: 'grn_cedar_mill_02',
          title: 'Cedar Mill vendor onboarding',
          meetingDate: '2026-11-12T10:30:00-08:00',
          dateBasis: 'meeting_at',
          providerCreatedAtMs: Date.UTC(2026, 10, 12, 18, 31),
          providerUpdatedAtMs: Date.UTC(2026, 10, 12, 19, 10),
          components: [
            {
              kind: 'summary',
              text: 'Reviewed Cedar Mill invoicing schedule and sample badge proofs. No transcript imported on Granola Basic.',
            },
            {
              kind: 'privateNotes',
              text: 'Confirm billing contact before December billing cycle.',
            },
          ],
          coverage: ['basicPlan30DayWindow', 'transcriptPlanLimited'],
        },
        importedAtMs: Date.UTC(2026, 10, 12, 19, 45),
        fetchedAtMs: Date.UTC(2026, 10, 28, 18, 10),
        revision: 1,
        available: true,
        localSummary: null,
        localSummaryRevision: 0,
      },
    },
    {
      provider: 'fireflies',
      scope: firefliesScope,
      scopeDisplayLabel: 'Fireflies · OwnedMeetings',
      entry: {
        source: {
          sourceId: 'ff_solstice_obs_03',
          title: 'Solstice Observatory hardware review',
          meetingDate: null,
          dateBasis: null,
          providerCreatedAtMs: Date.UTC(2026, 10, 21, 9, 42),
          providerUpdatedAtMs: Date.UTC(2026, 10, 21, 10, 5),
          components: [
            {
              kind: 'transcriptJson',
              text: JSON.stringify([
                {
                  speaker_name: 'Jordan',
                  start_time: 194,
                  text: 'The dome sensor harness ships from Portland on Tuesday.',
                },
                {
                  speaker_name: 'Priya',
                  start_time: 221,
                  text: 'I own the calibration checklist before Friday assembly.',
                },
              ]),
            },
            {
              kind: 'summaryJson',
              text: JSON.stringify({
                overview:
                  'Reviewed observatory dome sensor harness shipment and calibration readiness.',
                action_items: [
                  'Priya to finalize calibration checklist before Friday',
                ],
                keywords: ['dome sensor', 'Portland shipment', 'calibration'],
              }),
            },
            {
              kind: 'speakersJson',
              text: JSON.stringify([{ name: 'Jordan' }, { name: 'Priya' }]),
            },
            {
              kind: 'meetingInfoJson',
              text: JSON.stringify({
                duration_minutes: 28,
                source: 'fictional',
              }),
            },
          ],
          coverage: [
            'providerCreationDateNotMeetingDate',
            'appOutputsAndCustomSummarySectionsNotImported',
            'mediaNotImported',
          ],
        },
        importedAtMs: Date.UTC(2026, 10, 28, 18, 14),
        fetchedAtMs: Date.UTC(2026, 10, 28, 18, 14),
        revision: 1,
        available: true,
        localSummary: null,
        localSummaryRevision: 0,
      },
    },
    {
      provider: 'fireflies',
      scope: firefliesScope,
      scopeDisplayLabel: 'Fireflies · OwnedMeetings',
      providerLastScanAtMs: Date.UTC(2026, 10, 28, 18, 14),
      entry: {
        source: {
          sourceId: 'ff_linden_creek_04',
          title: 'Linden Creek contract scope',
          meetingDate: null,
          dateBasis: null,
          providerCreatedAtMs: Date.UTC(2026, 9, 15, 16, 0),
          providerUpdatedAtMs: null,
          components: [
            {
              kind: 'transcriptJson',
              text: JSON.stringify([
                {
                  speaker_name: 'Alex',
                  start_time: 85,
                  text: 'Hold off on renewal terms until revised pricing lands.',
                },
              ]),
            },
            {
              kind: 'summaryJson',
              text: JSON.stringify({
                overview:
                  'Initial renewal pricing discussion retained locally after provider marked item unavailable.',
              }),
            },
          ],
          coverage: [
            'providerCreationDateNotMeetingDate',
            'retainedComponentsNotConfirmed',
          ],
        },
        importedAtMs: Date.UTC(2026, 9, 16, 9, 0),
        // Older per-entry last-observed time than providerLastScanAtMs (rolling-window aged-out)
        fetchedAtMs: Date.UTC(2026, 10, 10, 12, 0),
        revision: 2,
        available: false,
        localSummary: null,
        localSummaryRevision: 0,
      },
    },
  ];

  return { providers, entries };
}
