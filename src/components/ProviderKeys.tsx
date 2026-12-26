import {
  useEffect,
  useId,
  useRef,
  useState,
  type FormEvent,
  type ReactNode,
} from 'react';
import { Check, ChevronDown, TriangleAlert } from 'lucide-react';
import {
  CURATED_CUE_MODELS,
  cueProviderName,
  cueUsage,
  defaultCueModel,
  keyStoreLabel,
  keyStoreName,
  keysStatus,
  providerPreferences,
  removeKey,
  setCueModelOverride,
  setCueRunningList,
  setCueUtterances,
  setLiveList,
  setCueProvider,
  setKey,
  setTranscriptionLanguage,
  setTranscriptionProvider,
  testKey,
  transcriptionLanguage,
  transcriptionProvider,
  watchKeys,
  watchPreviewPreferences,
  type CueProvider,
  type CueUsage,
  type KeyProvider,
  type KeyStatus,
  type KeyStore,
  type KeysStatus,
  type ProviderPreferences,
  type TranscriptionLanguage,
  type TranscriptionProvider,
} from '../lib/providerKeys';
import { MeetingNotesModel } from './MeetingNotesModel';
import './provider-keys.css';

const providers: {
  id: KeyProvider;
  name: string;
  category: 'transcription' | 'cues';
  shortRole: string;
  role: string;
  whereToGet: string;
}[] = [
  {
    id: 'deepgram',
    name: 'Deepgram',
    category: 'transcription',
    shortRole: 'Transcription',
    role: 'Live transcription and dictation. Billed by Deepgram per minute (480 min session cap).',
    whereToGet: 'Deepgram Console (console.deepgram.com) → API Keys',
  },
  {
    id: 'elevenlabs',
    name: 'ElevenLabs',
    category: 'transcription',
    shortRole: 'Transcription',
    role: 'Live transcription and dictation via Scribe v2 Realtime. Billed by ElevenLabs (480 min session cap).',
    whereToGet: 'ElevenLabs (elevenlabs.io) → Developers → API Keys',
  },
  {
    id: 'anthropic',
    name: 'Anthropic',
    category: 'cues',
    shortRole: 'Cues & notes',
    role: 'Cues, live list, Ask and meeting notes. Billed by Anthropic per token.',
    whereToGet: 'Anthropic Console (console.anthropic.com) → API Keys',
  },
  {
    id: 'openai',
    name: 'OpenAI',
    category: 'cues',
    shortRole: 'Cues & notes',
    role: 'Cues, live list, Ask and meeting notes, if selected. Billed by OpenAI per token.',
    whereToGet: 'OpenAI Platform (platform.openai.com) → API keys',
  },
  {
    id: 'gemini',
    name: 'Gemini',
    category: 'cues',
    shortRole: 'Cues & notes',
    role: 'Cues, live list, Ask and meeting notes, if selected. Billed by Google per token.',
    whereToGet: 'Google AI Studio (aistudio.google.com) → API keys',
  },
];

export function isKeysStatus(value: unknown): value is KeysStatus {
  const key = (v: unknown) =>
    !!v &&
    typeof v === 'object' &&
    ['notSet', 'set', 'rejected', 'unreadable'].includes(
      (v as KeyStatus).state,
    ) &&
    typeof (v as KeyStatus).verified === 'boolean';
  const candidate = value as KeysStatus | null;
  return (
    !!candidate &&
    typeof candidate === 'object' &&
    key(candidate.deepgram) &&
    (candidate.elevenlabs === undefined || key(candidate.elevenlabs)) &&
    key(candidate.anthropic) &&
    (!candidate.openai || key(candidate.openai)) &&
    (!candidate.gemini || key(candidate.gemini))
  );
}

function unreadableText(store: KeyStore | undefined) {
  if (store && !store.available) return 'Cannot be saved on this system yet';
  switch (store?.kind) {
    case 'credentialManager':
      return 'Could not be read from Windows Credential Manager. Save the key again.';
    case 'secretService':
      return 'Could not be read from the keyring. Unlock it or allow access, or save the key again.';
    default:
      return 'Could not be read from the Keychain. Unlock it or allow access, or save the key again.';
  }
}

const SAVED_KEY_MASK = '••••••••••••••••••••••••';
const SAVED_KEY_PLACEHOLDER = 'Paste a new key to replace the saved one';
const REJECTED_KEY_PLACEHOLDER = 'Paste a new key to replace the rejected one';
const UNREADABLE_KEY_PLACEHOLDER = 'Paste a key to save it again';

function stateText(
  name: string,
  status: KeyStatus | undefined,
  store: KeyStore | undefined,
  unavailable = false,
) {
  if (unavailable) return 'Unavailable';
  if (!status) return 'Checking…';
  if (status.state === 'notSet') return 'Not set';
  if (status.state === 'unreadable') return unreadableText(store);
  if (status.state === 'rejected')
    return `Rejected by ${name}. Replace it with a new key.`;
  return status.verified ? 'Saved · checked' : 'Saved · not checked yet';
}

function stateClass(status: KeyStatus | undefined, unavailable = false) {
  if (unavailable) return 'is-unreadable';
  if (!status) return 'is-checking';
  if (status.state === 'notSet') return 'is-not-set';
  if (status.state === 'set') return 'is-set';
  if (status.state === 'rejected') return 'is-rejected';
  return 'is-unreadable';
}

function message(error: unknown, fallback: string) {
  if (error instanceof Error && error.message) return error.message;
  if (typeof error === 'string' && error) return error;
  return fallback;
}

function removedFrom(kind: KeyStore['kind'] | undefined) {
  if (kind === 'credentialManager') return 'Windows Credential Manager';
  if (kind === 'secretService') return 'the keyring';
  return 'the Keychain';
}

/** Shown instead of a per-key error when this system has no store to keep
 * keys in (Linux without a keyring service). Nothing is kept elsewhere. */
function NoKeyStore({ store }: { store: KeyStore | undefined }) {
  if (!store || store.available) return null;
  return (
    <p className="provider-keys-error" role="status">
      Keys cannot be saved on this system yet. TalkQTE keeps them only in{' '}
      {keyStoreName(store.kind)}, and none answered for this login. On Ubuntu,
      sign in to a desktop session with GNOME Keyring (Passwords and Keys)
      unlocked, then reopen Settings. Live sessions need a transcription key and
      a cue key.
    </p>
  );
}

const dollars = (microUsd: number) => `$${(microUsd / 1_000_000).toFixed(2)}`;

function useProviderKeysData(
  includeUsage: boolean,
  onKeysChanged?: (status?: KeysStatus) => void,
) {
  const [status, setStatus] = useState<KeysStatus>();
  const [unavailable, setUnavailable] = useState(false);
  const [usage, setUsage] = useState<CueUsage | null>(null);
  const onKeysChangedRef = useRef(onKeysChanged);
  onKeysChangedRef.current = onKeysChanged;

  useEffect(() => {
    let live = true;
    let stop: (() => void) | undefined;
    const receive = (next: unknown, fromWatch: boolean) => {
      if (!live) return;
      if (isKeysStatus(next)) {
        setStatus(next);
        setUnavailable(false);
        if (fromWatch) onKeysChangedRef.current?.(next);
      } else setUnavailable(true);
    };
    keysStatus().then(
      (next) => receive(next, false),
      () => live && setUnavailable(true),
    );
    if (includeUsage) {
      cueUsage().then(
        (next) => live && setUsage(next ?? null),
        () => {},
      );
    }
    watchKeys((next) => receive(next, true)).then(
      (unlisten) => (live ? (stop = unlisten) : unlisten()),
      () => {},
    );
    return () => {
      live = false;
      stop?.();
    };
  }, [includeUsage]);

  return { status, setStatus, unavailable, setUnavailable, usage };
}

/** The person's own provider keys, active transcription & cue/notes provider &
 * model choices, and this session's use of them. Keys go to the secret store
 * through Rust and are never shown again; only their state comes back. */
export function ProviderKeys({
  onPreferencesChange,
  onKeysChanged,
}: {
  onPreferencesChange?: (provider?: TranscriptionProvider) => void;
  onKeysChanged?: (status?: KeysStatus) => void;
}) {
  const { status, setStatus, unavailable, setUnavailable, usage } =
    useProviderKeysData(true, onKeysChanged);
  const [selectedSttProvider, setSelectedSttProvider] =
    useState<TranscriptionProvider>('deepgram');
  const [prefs, setPrefs] = useState<ProviderPreferences | null>(null);

  useEffect(() => {
    let live = true;
    providerPreferences().then(
      (next) => live && setPrefs(next),
      () => {},
    );
    const stopPreview = watchPreviewPreferences((next) => {
      if (live) setPrefs(next);
    });
    return () => {
      live = false;
      stopPreview();
    };
  }, []);

  const activeProvider: CueProvider = prefs?.cueProvider ?? 'anthropic';
  const activeProviderName = cueProviderName(activeProvider);

  const usageLine = () => {
    if (!usage) {
      return `No session has used your ${activeProviderName} key yet.`;
    }
    let requestsLabel =
      usage.requestCap === null || usage.requestCap === undefined
        ? `${usage.requests} cue requests`
        : `${usage.requests} of ${usage.requestCap} cue requests`;
    if (
      usage.customModel ||
      usage.spentMicroUsd === null ||
      usage.spentMicroUsd === undefined
    ) {
      return `This session: ${requestsLabel}. Estimated spend unavailable for custom model ${usage.model}.`;
    }
    if (usage.listRequests) {
      requestsLabel += ` and ${usage.listRequests} list ${usage.listRequests === 1 ? 'update' : 'updates'}`;
    }
    return `This session: ${requestsLabel}, about ${dollars(usage.spentMicroUsd)} (an estimate, not your bill), model ${usage.model}.`;
  };

  const applyPrefs = (next: ProviderPreferences) => {
    setPrefs(next);
    onPreferencesChange?.();
  };

  return (
    <section className="provider-keys" aria-labelledby="provider-keys-title">
      <div className="provider-keys-intro">
        <h3 className="provider-keys-heading" id="provider-keys-title">
          Your API keys
        </h3>
        <p>
          Kept in {keyStoreName(status?.store?.kind)}, never shown again. Used
          only in live sessions and when you press Test key, ask a question,
          generate meeting notes or dictate.
        </p>
        <NoKeyStore store={status?.store} />
        {unavailable && (
          <p className="provider-keys-error" role="alert">
            Your keys could not be read. Try again later.
          </p>
        )}
      </div>

      <div className="provider-active-grid">
        <div className="provider-active-card">
          <h4 className="provider-active-heading">Transcription</h4>
          <ProviderChoice
            onChanged={(next) => {
              setSelectedSttProvider(next);
              onPreferencesChange?.(next);
            }}
          />
          <LanguageChoice provider={selectedSttProvider} />
        </div>
        <div className="provider-active-card">
          <h4 className="provider-active-heading">Cues &amp; meeting notes</h4>
          <CueProviderAndModelChoice
            prefs={prefs}
            onChange={applyPrefs}
            notesModelSlot={
              <MeetingNotesModel
                provider={activeProvider}
                prefs={prefs}
                onChange={applyPrefs}
              />
            }
          />
        </div>
      </div>

      <div className="provider-keys-list" aria-label="Provider API keys">
        {providers.map((provider) => {
          const selected =
            provider.id === selectedSttProvider ||
            provider.id === activeProvider;
          return (
            <KeyRow
              key={provider.id}
              provider={provider}
              selected={selected}
              status={status?.[provider.id]}
              store={status?.store}
              unavailable={unavailable}
              onStatus={(next) => {
                setStatus(next);
                setUnavailable(false);
                onKeysChanged?.(next);
                onPreferencesChange?.();
              }}
            />
          );
        })}
        <p className="provider-keys-usage" role="status">
          {usageLine()}
        </p>
      </div>
    </section>
  );
}

function CueProviderAndModelChoice({
  prefs,
  onChange,
  notesModelSlot,
}: {
  prefs: ProviderPreferences | null;
  onChange: (next: ProviderPreferences) => void;
  notesModelSlot?: ReactNode;
}) {
  const id = useId();
  const provider: CueProvider = prefs?.cueProvider ?? 'anthropic';
  const defaultModel = defaultCueModel(provider);
  const curated = CURATED_CUE_MODELS[provider];
  const effectiveCue = prefs?.effectiveCueModel ?? defaultModel;
  const isCuratedSelected = curated.some((m) => m.id === effectiveCue);
  const [customDraft, setCustomDraft] = useState(
    prefs?.effectiveCueCustom ? (prefs.cueModelOverride ?? '') : '',
  );
  const [busy, setBusy] = useState(false);
  const [error, setError] = useState('');
  const [note, setNote] = useState('');

  useEffect(() => {
    setCustomDraft(
      prefs?.effectiveCueCustom ? (prefs.cueModelOverride ?? '') : '',
    );
  }, [prefs?.cueProvider, prefs?.cueModelOverride, prefs?.effectiveCueCustom]);

  // Opens by itself when it holds a choice or a notice, and then stays as the
  // person has it: an answer given inside must not close it on them.
  const [advanced, setAdvanced] = useState(false);
  const holdsChoice = !!prefs?.cueModelOverride || !!prefs?.notesModelNotice;
  useEffect(() => {
    if (holdsChoice) setAdvanced(true);
  }, [holdsChoice]);

  // Keep's own button goes away with the notice, so focus moves to the menu
  // it answered for, once that can take it.
  const menu = useRef<HTMLSelectElement>(null);
  const focusMenu = useRef(false);
  useEffect(() => {
    if (busy || !focusMenu.current) return;
    focusMenu.current = false;
    menu.current?.focus();
  });
  const keepCue = () => {
    focusMenu.current = true;
    return changeCuratedCue(effectiveCue);
  };

  const changeProvider = async (next: CueProvider) => {
    setBusy(true);
    setError('');
    setNote('');
    try {
      const updated = await setCueProvider(next);
      onChange(updated);
      setNote(
        `Cue and meeting notes provider set to ${cueProviderName(next)} (${updated.effectiveCueModel} for cues).`,
      );
    } catch (failure) {
      setError(message(failure, 'The provider was not changed.'));
    } finally {
      setBusy(false);
    }
  };

  const changeCuratedCue = async (modelId: string) => {
    setBusy(true);
    setError('');
    setNote('');
    try {
      const override = modelId === defaultModel ? null : modelId;
      const updated = await setCueModelOverride(override);
      onChange(updated);
      setNote(`Cue model set to ${updated.effectiveCueModel}.`);
    } catch (failure) {
      setError(message(failure, 'The cue model was not changed.'));
    } finally {
      setBusy(false);
    }
  };

  const [listNote, setListNote] = useState('');
  const [listError, setListError] = useState('');
  const changeRunningList = async (on: boolean) => {
    setBusy(true);
    setListError('');
    setListNote('');
    try {
      const updated = await setCueRunningList(on);
      onChange(updated);
      setListNote(
        updated.cueRunningList
          ? 'Running list on from the next live session.'
          : 'Running list off from the next live session.',
      );
    } catch (failure) {
      setListError(
        message(failure, 'The running list setting was not changed.'),
      );
    } finally {
      setBusy(false);
    }
  };

  const [joinNote, setJoinNote] = useState('');
  const [joinError, setJoinError] = useState('');
  const changeUtterances = async (on: boolean) => {
    setBusy(true);
    setJoinError('');
    setJoinNote('');
    try {
      const updated = await setCueUtterances(on);
      onChange(updated);
      setJoinNote(
        updated.cueUtterances
          ? 'Line joining on from the next live session.'
          : 'Line joining off from the next live session.',
      );
    } catch (failure) {
      setJoinError(
        message(failure, 'The line joining setting was not changed.'),
      );
    } finally {
      setBusy(false);
    }
  };

  const [liveListNote, setLiveListNote] = useState('');
  const [liveListError, setLiveListError] = useState('');
  const changeLiveList = async (on: boolean) => {
    setBusy(true);
    setLiveListError('');
    setLiveListNote('');
    try {
      const updated = await setLiveList(on);
      onChange(updated);
      setLiveListNote(
        updated.liveList
          ? 'Live list on from the next live session.'
          : 'Live list off from the next live session.',
      );
    } catch (failure) {
      setLiveListError(
        message(failure, 'The live list setting was not changed.'),
      );
    } finally {
      setBusy(false);
    }
  };

  const saveCustomCue = async (event: FormEvent) => {
    event.preventDefault();
    setBusy(true);
    setError('');
    setNote('');
    try {
      const trimmed = customDraft.trim();
      const updated = await setCueModelOverride(trimmed || null);
      onChange(updated);
      setNote(
        updated.effectiveCueCustom
          ? `Custom cue model saved: ${updated.effectiveCueModel}.`
          : `Using the default cue model: ${updated.effectiveCueModel}.`,
      );
    } catch (failure) {
      setError(message(failure, 'The custom model ID was not saved.'));
    } finally {
      setBusy(false);
    }
  };

  return (
    <>
      <div className="provider-key provider-language">
        <label htmlFor={`${id}-cue-provider`}>Cue &amp; notes provider</label>
        <select
          id={`${id}-cue-provider`}
          value={provider}
          disabled={!prefs || busy}
          aria-describedby={`${id}-cue-provider-help${error ? ` ${id}-cue-error` : ''}`}
          onChange={(event) =>
            void changeProvider(event.target.value as CueProvider)
          }
        >
          <option value="anthropic">Anthropic</option>
          <option value="openai">OpenAI</option>
          <option value="gemini">Gemini</option>
        </select>
        <p id={`${id}-cue-provider-help`} className="provider-key-role">
          Used from the next live session, question or meeting notes. Never
          falls back to another service if a request fails.
        </p>
      </div>

      <div className="provider-key provider-language">
        <label htmlFor={`${id}-cue-model`}>Cue model</label>
        <select
          id={`${id}-cue-model`}
          ref={menu}
          value={isCuratedSelected ? effectiveCue : '__custom__'}
          disabled={!prefs || busy}
          aria-describedby={
            [
              prefs?.cueModelNotice && `${id}-cue-retired`,
              error && `${id}-cue-error`,
            ]
              .filter(Boolean)
              .join(' ') || undefined
          }
          onChange={(event) => {
            if (event.target.value !== '__custom__') {
              void changeCuratedCue(event.target.value);
            }
          }}
        >
          {curated.map((option) => (
            <option key={option.id} value={option.id}>
              {option.label}
            </option>
          ))}
          {!isCuratedSelected && (
            <option value="__custom__">
              {prefs?.effectiveCueCustom
                ? `Custom: ${effectiveCue}`
                : `${effectiveCue} (your earlier choice)`}
            </option>
          )}
        </select>
        {prefs?.cueModelNotice && (
          <>
            <p id={`${id}-cue-retired`} className="provider-key-note">
              {prefs.cueModelNotice}
            </p>
            <div className="provider-key-actions">
              <button
                type="button"
                className="secondary-button provider-key-btn"
                disabled={busy}
                onClick={() => void keepCue()}
              >
                Keep {effectiveCue}
              </button>
            </div>
          </>
        )}

        {error ? (
          <p
            id={`${id}-cue-error`}
            className="provider-keys-error"
            role="alert"
          >
            {error}
          </p>
        ) : (
          note && (
            <p className="provider-key-note" role="status">
              {note}
            </p>
          )
        )}

        <details
          className="provider-advanced"
          open={advanced}
          onToggle={(event) => setAdvanced(event.currentTarget.open)}
        >
          <summary>Custom model ID &amp; meeting notes model</summary>
          <form className="provider-advanced-body" onSubmit={saveCustomCue}>
            <label htmlFor={`${id}-custom-cue-model`}>
              Custom cue model ID (optional)
            </label>
            <input
              id={`${id}-custom-cue-model`}
              type="text"
              value={customDraft}
              maxLength={96}
              autoComplete="off"
              autoCapitalize="off"
              spellCheck={false}
              disabled={!prefs || busy}
              placeholder={`Leave blank for the default (${defaultModel})`}
              aria-describedby={`${id}-custom-cue-help${error ? ` ${id}-cue-error` : ''}`}
              onChange={(event) => setCustomDraft(event.target.value)}
            />
            <p id={`${id}-custom-cue-help`} className="provider-key-role">
              Leave blank to use the default ({defaultModel}). Custom model IDs
              have no fixed request or spend cap; estimated dollar spend is
              unavailable for models outside the built-in price table.
            </p>
            <div className="provider-key-actions">
              <button
                type="submit"
                className="secondary-button provider-key-btn"
                disabled={!prefs || busy}
              >
                Save cue model
              </button>
              {prefs?.cueModelOverride && !prefs.cueModelNotice && (
                <button
                  type="button"
                  className="secondary-button provider-key-btn"
                  disabled={busy}
                  onClick={() => {
                    setCustomDraft('');
                    void changeCuratedCue(defaultModel);
                  }}
                >
                  Use the default
                </button>
              )}
            </div>
          </form>
          {notesModelSlot}
        </details>
      </div>

      <div className="provider-key provider-language provider-running-list-row">
        <label className="provider-running-list">
          <input
            type="checkbox"
            checked={prefs?.cueRunningList ?? true}
            disabled={!prefs || busy}
            aria-describedby={`${id}-running-list-help ${id}-running-list-more${listError ? ` ${id}-running-list-error` : ''}`}
            onChange={(event) => void changeRunningList(event.target.checked)}
          />
          <span>Send a running list of earlier key lines</span>
        </label>
        <p id={`${id}-running-list-help`} className="provider-key-role">
          On by default. Each cue request also carries up to 8 earlier key lines
          from the session.
        </p>
        <details className="settings-more">
          <summary>What is sent</summary>
          <p id={`${id}-running-list-more`} className="provider-key-role">
            On, from the next live session, TalkQTE keeps a short list of
            earlier key lines: each request also carries up to 8 earlier lines
            from that session that mention a date, a commitment, a decision or a
            number, picked in the app by fixed word rules. Cues may then also
            ask about a missing date or owner, and cues that only repeat those
            lines are dropped. Off, each cue request carries only speech from
            the last 18 seconds, plus any lines the cue on screen cites. The
            session review says which applies; nothing is kept after the session
            stops.
          </p>
        </details>
        {listError ? (
          <p
            id={`${id}-running-list-error`}
            className="provider-keys-error"
            role="alert"
          >
            {listError}
          </p>
        ) : (
          listNote && (
            <p className="provider-key-note" role="status">
              {listNote}
            </p>
          )
        )}
      </div>

      <div className="provider-key provider-language provider-running-list-row">
        <label className="provider-running-list">
          <input
            type="checkbox"
            checked={prefs?.cueUtterances ?? true}
            disabled={!prefs || busy}
            aria-describedby={`${id}-join-help${joinError ? ` ${id}-join-error` : ''}`}
            onChange={(event) => void changeUtterances(event.target.checked)}
          />
          <span>Join each speaker's split lines</span>
        </label>
        <p id={`${id}-join-help`} className="provider-key-role">
          On by default. Transcription often splits one sentence across lines;
          cue requests join them so the model reads whole sentences. The same
          lines are sent either way.
        </p>
        {joinError ? (
          <p
            id={`${id}-join-error`}
            className="provider-keys-error"
            role="alert"
          >
            {joinError}
          </p>
        ) : (
          joinNote && (
            <p className="provider-key-note" role="status">
              {joinNote}
            </p>
          )
        )}
      </div>

      <div className="provider-key provider-language provider-running-list-row">
        <label className="provider-running-list">
          <input
            type="checkbox"
            data-testid="live-list-setting"
            checked={prefs?.liveList ?? true}
            disabled={!prefs || busy}
            aria-describedby={`${id}-live-list-help ${id}-live-list-more${liveListError ? ` ${id}-live-list-error` : ''}`}
            onChange={(event) => void changeLiveList(event.target.checked)}
          />
          <span>Keep a quiet live list</span>
        </label>
        <p id={`${id}-live-list-help`} className="provider-key-role">
          On by default. About once a minute, a separate request keeps the
          topics talked about, without interrupting.
        </p>
        <details className="settings-more">
          <summary>What is sent</summary>
          <p id={`${id}-live-list-more`} className="provider-key-role">
            On, from the next live session, about once a minute and once more
            when the session stops, a separate request sends the lines since the
            last list request plus up to 8 earlier lines, labelled only Speaker,
            with the list so far and the session name, if you set one. The
            answer shows in the notebook and the dock. It stops when cues are
            paused or off. Off, no list requests are sent.
          </p>
        </details>
        {liveListError ? (
          <p
            id={`${id}-live-list-error`}
            className="provider-keys-error"
            role="alert"
          >
            {liveListError}
          </p>
        ) : (
          liveListNote && (
            <p className="provider-key-note" role="status">
              {liveListNote}
            </p>
          )
        )}
      </div>
    </>
  );
}

/** Provider key rows reused inside onboarding step 2 with identical behavior
 * and controls to Settings -> Your API keys. */
export function ProviderKeysRows({
  showWhereToGet = false,
  onKeysChanged,
  selectedTranscriptionProvider = 'deepgram',
  selectedCueProvider = 'anthropic',
}: {
  showWhereToGet?: boolean;
  onKeysChanged?: (status?: KeysStatus) => void;
  selectedTranscriptionProvider?: TranscriptionProvider;
  selectedCueProvider?: CueProvider;
}) {
  const { status, setStatus, unavailable, setUnavailable } =
    useProviderKeysData(false, onKeysChanged);

  return (
    <div className="provider-keys-list provider-keys-embedded">
      {unavailable && (
        <p className="provider-keys-error" role="alert">
          Your keys could not be read. Try again later.
        </p>
      )}
      <NoKeyStore store={status?.store} />
      {providers.map((provider) => (
        <KeyRow
          key={provider.id}
          provider={provider}
          selected={
            provider.id === selectedTranscriptionProvider ||
            provider.id === selectedCueProvider
          }
          status={status?.[provider.id]}
          store={status?.store}
          unavailable={unavailable}
          showWhereToGet={showWhereToGet}
          embedded
          onStatus={(next) => {
            setStatus(next);
            setUnavailable(false);
            onKeysChanged?.(next);
          }}
        />
      ))}
    </div>
  );
}

function KeyRow({
  provider,
  selected = false,
  status,
  store,
  unavailable = false,
  showWhereToGet = false,
  embedded = false,
  onStatus,
}: {
  provider: (typeof providers)[number];
  selected?: boolean;
  status: KeyStatus | undefined;
  store: KeyStore | undefined;
  unavailable?: boolean;
  showWhereToGet?: boolean;
  /** In setup, directly under the step's level-one heading; in Settings,
   * under Your API keys. */
  embedded?: boolean;
  onStatus: (status: KeysStatus) => void;
}) {
  const id = useId();
  const Heading = embedded ? 'h2' : 'h4';
  const formRef = useRef<HTMLFormElement>(null);
  const inputRef = useRef<HTMLInputElement>(null);
  const replaceButtonRef = useRef<HTMLButtonElement>(null);
  const pendingFocusRef = useRef<'input' | 'replace' | null>(null);
  const [draft, setDraft] = useState('');
  const [replacing, setReplacing] = useState(false);
  const [busy, setBusy] = useState<'save' | 'test' | 'remove' | null>(null);
  const [error, setError] = useState('');
  const [note, setNote] = useState('');
  const noStore = !!store && !store.available;
  const stored = !!status && status.state !== 'notSet' && !noStore;
  const badgeClass =
    busy === 'test' ? 'is-checking' : stateClass(status, unavailable);
  const isSaved = status?.state === 'set' && !noStore && !unavailable;
  const isRejected = status?.state === 'rejected' && !noStore && !unavailable;
  const isWarningBadge =
    badgeClass === 'is-rejected' || badgeClass === 'is-unreadable';
  const needsAttention =
    isWarningBadge || (selected && status?.state === 'notSet');
  const [expanded, setExpanded] = useState<boolean | null>(null);
  const isOpen = expanded !== null ? expanded : needsAttention || !!error;
  const showInput = !isSaved || replacing;
  const inputPlaceholder = noStore
    ? 'Cannot be saved on this system yet'
    : isSaved
      ? SAVED_KEY_PLACEHOLDER
      : isRejected
        ? REJECTED_KEY_PLACEHOLDER
        : status?.state === 'unreadable' && !unavailable
          ? UNREADABLE_KEY_PLACEHOLDER
          : undefined;

  useEffect(() => {
    if (!isSaved) setReplacing(false);
  }, [isSaved]);

  useEffect(() => {
    const target = pendingFocusRef.current;
    if (!target || busy !== null) return;
    if (target === 'input' && showInput && inputRef.current) {
      pendingFocusRef.current = null;
      inputRef.current.focus();
    } else if (target === 'replace' && !showInput && replaceButtonRef.current) {
      pendingFocusRef.current = null;
      replaceButtonRef.current.focus();
    }
  }, [showInput, busy]);

  const startReplace = () => {
    pendingFocusRef.current = 'input';
    setReplacing(true);
    setError('');
    setNote('');
  };

  const cancelReplace = () => {
    pendingFocusRef.current = 'replace';
    setReplacing(false);
    setDraft('');
    setError('');
  };

  const run = async (
    action: 'save' | 'test' | 'remove',
    work: () => Promise<KeysStatus>,
    done: (status: KeysStatus) => string,
  ) => {
    const focusInRow = !!formRef.current?.contains(document.activeElement);
    if (action === 'save' && focusInRow) {
      pendingFocusRef.current = 'replace';
    }
    // Remove key has nothing left to remove, so the focus goes to the field.
    if (action === 'remove' && focusInRow) pendingFocusRef.current = 'input';
    setExpanded(true);
    setBusy(action);
    setError('');
    setNote('');
    try {
      const next = await work();
      if (action === 'save') {
        setDraft('');
        setReplacing(false);
      }
      if (isKeysStatus(next)) {
        onStatus(next);
        setNote(done(next));
      }
    } catch (failure) {
      // Save key is disabled again once the refused key is cleared.
      pendingFocusRef.current =
        action === 'save' && focusInRow ? 'input' : null;
      if (action === 'save') {
        // A refused key is not kept on screen or in memory longer than needed.
        setDraft('');
      }
      setError(message(failure, 'Nothing was changed. Try again.'));
    } finally {
      setBusy(null);
    }
  };

  const save = (event: FormEvent) => {
    event.preventDefault();
    if (!draft.trim() || busy) return;
    void run(
      'save',
      () => setKey(provider.id, draft),
      () => `${provider.name} key saved. It was not checked.`,
    );
  };

  return (
    <form
      ref={formRef}
      className={`provider-key${isOpen ? ' is-open' : ' is-collapsed'}`}
      aria-labelledby={`${id}-name`}
      onSubmit={save}
    >
      <div className="provider-key-head">
        <div className="provider-key-title-group">
          <Heading id={`${id}-name`} className="provider-key-name">
            {provider.name}
          </Heading>
          <span className="provider-key-role-tag">{provider.shortRole}</span>
          {selected && (
            <span className="provider-key-active-tag">Selected</span>
          )}
        </div>
        <div className="provider-key-head-right">
          <p id={`${id}-state`} className={`provider-key-state ${badgeClass}`}>
            {badgeClass === 'is-set' && (
              <Check size={13} strokeWidth={2.5} aria-hidden="true" />
            )}
            {isWarningBadge && (
              <TriangleAlert size={14} strokeWidth={2.25} aria-hidden="true" />
            )}
            <span>
              {busy === 'test'
                ? 'Checking…'
                : stateText(provider.name, status, store, unavailable)}
            </span>
          </p>
          <button
            type="button"
            className="secondary-button provider-key-toggle"
            aria-expanded={isOpen}
            aria-controls={`${id}-panel`}
            aria-label={`${isOpen ? 'Hide' : 'Configure'} ${provider.name} key`}
            onClick={() => setExpanded(!isOpen)}
          >
            <span>{isOpen ? 'Hide' : 'Configure'}</span>
            <ChevronDown
              size={14}
              aria-hidden="true"
              className={isOpen ? 'is-rotated' : undefined}
            />
          </button>
        </div>
      </div>
      {isOpen && (
        <div id={`${id}-panel`} className="provider-key-body">
          <p id={`${id}-role`} className="provider-key-role">
            {provider.role}
          </p>
          {showWhereToGet && (
            <p className="provider-key-where">
              <strong>Where to get one:</strong> {provider.whereToGet}
            </p>
          )}
          {showInput ? (
            <>
              <label htmlFor={`${id}-input`}>
                {stored
                  ? `Replace ${provider.name} key`
                  : `${provider.name} API key`}
              </label>
              <input
                ref={inputRef}
                id={`${id}-input`}
                type="password"
                className={isRejected ? 'is-rejected' : undefined}
                value={draft}
                placeholder={inputPlaceholder}
                autoComplete="off"
                autoCapitalize="off"
                spellCheck={false}
                maxLength={512}
                disabled={noStore}
                aria-describedby={`${id}-state${error ? ` ${id}-error` : ''}`}
                onChange={(event) => setDraft(event.target.value)}
              />
            </>
          ) : (
            <div className="provider-key-stored">
              <span className="provider-key-mask" aria-hidden="true">
                {SAVED_KEY_MASK}
              </span>
              <span className="provider-key-stored-note">
                <span className="visually-hidden">{provider.name} key </span>
                Stored in {keyStoreLabel(store?.kind)}
              </span>
            </div>
          )}
          <div className="provider-key-actions">
            {showInput ? (
              <>
                <button
                  type="submit"
                  className="primary-button provider-key-btn"
                  disabled={noStore || !draft.trim() || busy !== null}
                >
                  {busy === 'save' ? 'Saving…' : 'Save key'}
                </button>
                {isSaved && (
                  <button
                    type="button"
                    className="secondary-button provider-key-btn"
                    disabled={busy !== null}
                    onClick={cancelReplace}
                  >
                    Cancel
                  </button>
                )}
              </>
            ) : (
              <button
                ref={replaceButtonRef}
                type="button"
                className="secondary-button provider-key-btn"
                disabled={busy !== null}
                onClick={startReplace}
              >
                Replace key
              </button>
            )}
            <button
              type="button"
              className="secondary-button provider-key-btn"
              disabled={!stored || busy !== null}
              onClick={() =>
                void run(
                  'test',
                  () => testKey(provider.id),
                  (next) =>
                    next[provider.id]?.state === 'rejected'
                      ? `${provider.name} rejected the key. Paste a new key above and press Save key.`
                      : `${provider.name} accepted the key.`,
                )
              }
            >
              {busy === 'test' ? 'Checking…' : 'Test key'}
            </button>
            <button
              type="button"
              className="secondary-button provider-key-btn provider-key-remove"
              disabled={!stored || busy !== null}
              onClick={() =>
                void run(
                  'remove',
                  () => removeKey(provider.id),
                  () =>
                    `${provider.name} key removed from ${removedFrom(store?.kind)}.`,
                )
              }
            >
              {busy === 'remove' ? 'Removing…' : 'Remove key'}
            </button>
          </div>
          {error ? (
            <p id={`${id}-error`} className="provider-keys-error" role="alert">
              {error}
            </p>
          ) : (
            <p className="provider-key-note" role="status">
              {note}
            </p>
          )}
        </div>
      )}
    </form>
  );
}

/** Which cloud service transcribes the next live session. */
function ProviderChoice({
  onChanged,
}: {
  onChanged: (provider: TranscriptionProvider) => void;
}) {
  const id = useId();
  const [provider, setProvider] = useState<TranscriptionProvider>();
  const [error, setError] = useState('');
  useEffect(() => {
    let live = true;
    transcriptionProvider().then(
      (value) => {
        if (!live) return;
        const normalized = value === 'elevenlabs' ? 'elevenlabs' : 'deepgram';
        setProvider(normalized);
        onChanged(normalized);
      },
      () => live && setProvider('deepgram'),
    );
    return () => {
      live = false;
    };
  }, []);
  return (
    <div className="provider-key provider-language">
      <label htmlFor={`${id}-provider`}>Transcription provider</label>
      <select
        id={`${id}-provider`}
        value={provider ?? 'deepgram'}
        disabled={provider === undefined}
        aria-describedby={`${id}-provider-help${error ? ` ${id}-provider-error` : ''}`}
        onChange={(event) => {
          const next =
            event.target.value === 'elevenlabs' ? 'elevenlabs' : 'deepgram';
          setError('');
          setTranscriptionProvider(next).then(
            (value) => {
              setProvider(value);
              onChanged(value);
            },
            (failure) =>
              setError(
                message(failure, 'The transcription provider was not changed.'),
              ),
          );
        }}
      >
        <option value="deepgram">Deepgram</option>
        <option value="elevenlabs">ElevenLabs</option>
      </select>
      <p id={`${id}-provider-help`} className="provider-key-role">
        Used for dictation and from the next live session.
      </p>
      {error && (
        <p
          id={`${id}-provider-error`}
          className="provider-keys-error"
          role="alert"
        >
          {error}
        </p>
      )}
    </div>
  );
}

/** One plain control: which language the active provider transcribes in the
 * next live session. */
function LanguageChoice({ provider }: { provider: TranscriptionProvider }) {
  const id = useId();
  const [language, setLanguage] = useState<TranscriptionLanguage>();
  const [error, setError] = useState('');
  useEffect(() => {
    let live = true;
    transcriptionLanguage().then(
      (value) => live && setLanguage(value === 'multi' ? 'multi' : 'en'),
      () => live && setLanguage('en'),
    );
    return () => {
      live = false;
    };
  }, []);
  return (
    <div className="provider-key provider-language">
      <label htmlFor={`${id}-language`}>Transcription language</label>
      <select
        id={`${id}-language`}
        value={language ?? 'en'}
        disabled={language === undefined}
        aria-describedby={`${id}-language-help${error ? ` ${id}-language-error` : ''}`}
        onChange={(event) => {
          const next = event.target.value === 'multi' ? 'multi' : 'en';
          setError('');
          setTranscriptionLanguage(next).then(
            (value) => setLanguage(value),
            (failure) =>
              setError(message(failure, 'The language was not changed.')),
          );
        }}
      >
        <option value="en">English</option>
        <option value="multi">Multilingual</option>
      </select>
      <p id={`${id}-language-help`} className="provider-key-role">
        Used for dictation and from the next live session.
      </p>
      <details className="provider-advanced">
        <summary>Language billing &amp; cue notes</summary>
        <p className="provider-key-role">
          {provider === 'elevenlabs'
            ? 'English sets language_code=en; Multilingual lets ElevenLabs Scribe v2 Realtime detect languages automatically.'
            : 'Multilingual follows several languages and switches between them, and Deepgram bills it at a higher rate than English.'}{' '}
          Phrase-rule cues understand English only; a question that opens with
          your name and ends in a question mark is noticed in any language;
          model cues work on what the model understands.
        </p>
      </details>
      {error && (
        <p
          id={`${id}-language-error`}
          className="provider-keys-error"
          role="alert"
        >
          {error}
        </p>
      )}
    </div>
  );
}
