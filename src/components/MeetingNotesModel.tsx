import { useEffect, useId, useRef, useState, type FormEvent } from 'react';
import {
  meetingNotesModel,
  notesModelsFor,
  setMeetingNotesModel,
} from '../lib/meetingNotes';
import {
  cueProviderName,
  defaultNotesModelFor,
  setNotesModelOverride,
  type CueProvider,
  type ProviderPreferences,
} from '../lib/providerKeys';

/** Settings: which curated or custom model writes meeting notes for the active
 * provider. Applies to the next notes request; nothing is sent by choosing. */
export function MeetingNotesModel({
  provider = 'anthropic',
  unread = false,
  prefs,
  onChange,
}: {
  provider?: CueProvider;
  /** The saved choices could not be read, so no model is shown. */
  unread?: boolean;
  prefs?: ProviderPreferences | null;
  onChange?: (next: ProviderPreferences) => void;
}) {
  const id = useId();
  const options = notesModelsFor(provider);
  const defaultModel = defaultNotesModelFor(provider);
  const [model, setModel] = useState<string>();
  const [customDraft, setCustomDraft] = useState(
    prefs?.effectiveNotesCustom ? (prefs.notesModelOverride ?? '') : '',
  );
  const [busy, setBusy] = useState(false);
  const [error, setError] = useState('');
  const [note, setNote] = useState('');

  useEffect(() => {
    if (prefs) {
      setModel(prefs.effectiveNotesModel);
      setCustomDraft(
        prefs.effectiveNotesCustom ? (prefs.notesModelOverride ?? '') : '',
      );
      return;
    }
    let live = true;
    meetingNotesModel().then(
      (value) => live && setModel(value),
      () => live && setModel(options[0].id),
    );
    return () => {
      live = false;
    };
  }, [prefs, options]);

  const effective = model ?? options[0].id;
  const isCurated = options.some((option) => option.id === effective);

  const selectCurated = async (nextId: string) => {
    setBusy(true);
    setError('');
    setNote('');
    try {
      const saved = await setMeetingNotesModel(nextId);
      setModel(saved);
      if (prefs && onChange) {
        onChange({
          ...prefs,
          notesModel: saved,
          notesModelOverride: saved === defaultModel ? null : saved,
          effectiveNotesModel: saved,
          effectiveNotesCustom: false,
          notesModelNotice: undefined,
        });
      }
      setCustomDraft('');
      setNote(`Meeting notes model set to ${saved}.`);
    } catch {
      setError('The choice was not changed.');
    } finally {
      setBusy(false);
    }
  };

  // Keep's own button goes away with the notice, so focus moves to the menu
  // it answered for, once that can take it.
  const menu = useRef<HTMLSelectElement>(null);
  const focusMenu = useRef(false);
  useEffect(() => {
    if (busy || !focusMenu.current) return;
    focusMenu.current = false;
    menu.current?.focus();
  });
  const keep = () => {
    focusMenu.current = true;
    return selectCurated(effective);
  };

  const saveCustom = async (event: FormEvent) => {
    event.preventDefault();
    setBusy(true);
    setError('');
    setNote('');
    try {
      const trimmed = customDraft.trim();
      const updated = await setNotesModelOverride(trimmed || null);
      setModel(updated.effectiveNotesModel);
      onChange?.(updated);
      setNote(
        updated.effectiveNotesCustom
          ? `Custom meeting notes model saved: ${updated.effectiveNotesModel}.`
          : `Using the default meeting notes model: ${updated.effectiveNotesModel}.`,
      );
    } catch (failure) {
      setError(
        failure instanceof Error && failure.message
          ? failure.message
          : 'The custom model ID was not saved.',
      );
    } finally {
      setBusy(false);
    }
  };

  return (
    <form className="provider-key provider-language" onSubmit={saveCustom}>
      <label htmlFor={`${id}-model`}>Model for meeting notes</label>
      <select
        id={`${id}-model`}
        ref={menu}
        value={unread ? '' : isCurated ? effective : '__custom__'}
        disabled={unread || model === undefined || busy}
        aria-describedby={`${id}-help${prefs?.notesModelNotice ? ` ${id}-retired` : ''}${error ? ` ${id}-error` : ''}`}
        onChange={(event) => {
          if (event.target.value !== '__custom__') {
            void selectCurated(event.target.value);
          }
        }}
      >
        {unread && <option value="">Could not be read</option>}
        {options.map((option) => (
          <option key={option.id} value={option.id}>
            {option.label} · {option.cost}
          </option>
        ))}
        {!isCurated && (
          <option value="__custom__">
            {prefs && !prefs.effectiveNotesCustom
              ? `${effective} (your earlier choice)`
              : `Custom: ${effective}`}
          </option>
        )}
      </select>
      {prefs?.notesModelNotice && (
        <>
          <p id={`${id}-retired`} className="provider-key-note">
            {prefs.notesModelNotice}
          </p>
          <div className="provider-key-actions">
            <button
              type="button"
              className="secondary-button provider-key-btn"
              disabled={busy}
              onClick={() => void keep()}
            >
              Keep {effective}
            </button>
          </div>
        </>
      )}
      {error ? (
        <p id={`${id}-error`} className="provider-keys-error" role="alert">
          {error}
        </p>
      ) : (
        note && (
          <p className="provider-key-note" role="status">
            {note}
          </p>
        )
      )}
      <label htmlFor={`${id}-custom-model`}>
        Custom meeting notes model ID (optional)
      </label>
      <input
        id={`${id}-custom-model`}
        type="text"
        value={customDraft}
        maxLength={96}
        autoComplete="off"
        autoCapitalize="off"
        spellCheck={false}
        disabled={unread || model === undefined || busy}
        placeholder={`Leave blank for the default (${defaultModel})`}
        aria-describedby={`${id}-help${error ? ` ${id}-error` : ''}`}
        onChange={(event) => setCustomDraft(event.target.value)}
      />
      <div className="provider-key-actions">
        <button
          type="submit"
          className="secondary-button provider-key-btn"
          disabled={unread || model === undefined || busy}
        >
          Save notes model
        </button>
        {prefs?.notesModelOverride && !prefs.notesModelNotice && (
          <button
            type="button"
            className="secondary-button provider-key-btn"
            disabled={busy}
            onClick={() => {
              setCustomDraft('');
              void selectCurated(defaultModel);
            }}
          >
            Use the default
          </button>
        )}
      </div>
      <p id={`${id}-help`} className="provider-key-role">
        Uses your {cueProviderName(provider)} key for post-call notes (at most
        one reviewed retry after failed validation). Leave custom blank for the
        curated model; cost estimates are unavailable for custom IDs.
      </p>
    </form>
  );
}
