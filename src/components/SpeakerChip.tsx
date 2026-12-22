import { useEffect, useId, useRef, useState } from 'react';
import { Pencil } from 'lucide-react';
import type { SpeakerOption } from '../lib/speakerMerges';

/** Clickable remote speaker chip (`Speaker 1`, or a custom name) that opens a
 * lightweight inline rename input and optional 1-click label chips, updating
 * all lines for that speaker. When other speakers were heard, it also offers
 * "Same person as" (join this speaker's lines to another's label) and splits
 * back out any speaker already joined to this one. */
export function SpeakerChip({
  speakerId,
  label,
  accessibleLabel = label,
  quickLabels,
  mergeTargets,
  joinedSpeakers,
  disabled,
  isEditing,
  onStartEdit,
  onCancelEdit,
  onRename,
  onMerge,
  onSplit,
}: {
  speakerId: number;
  label: string;
  accessibleLabel?: string;
  quickLabels?: string[];
  /** Other speakers this one can be marked as the same person as. */
  mergeTargets?: SpeakerOption[];
  /** Speakers already joined to this one, each offered a split. */
  joinedSpeakers?: SpeakerOption[];
  disabled?: boolean;
  isEditing: boolean;
  onStartEdit: () => void;
  onCancelEdit: () => void;
  onRename: (speakerId: number, name: string) => Promise<void> | void;
  onMerge?: (speakerId: number, intoSpeakerId: number) => Promise<void> | void;
  onSplit?: (speakerId: number) => Promise<void> | void;
}) {
  const [draft, setDraft] = useState(label);
  const [saving, setSaving] = useState(false);
  const [error, setError] = useState('');
  const errorId = useId();
  const chipRef = useRef<HTMLButtonElement>(null);
  const inputRef = useRef<HTMLInputElement>(null);
  const cancellingRef = useRef(false);
  const restoreFocusRef = useRef(false);
  const committedRef = useRef(false);

  // Another control may have renamed this speaker since the last edit. Take
  // the current name before the field appears: replacing it afterwards moves
  // the caret, and a name typed meanwhile is added to the old one.
  const [opened, setOpened] = useState(false);
  if (isEditing !== opened) {
    setOpened(isEditing);
    if (isEditing) {
      setDraft(label);
      setError('');
    }
  }

  const wasEditing = useRef(false);
  useEffect(() => {
    const starting = isEditing && !wasEditing.current;
    wasEditing.current = isEditing;
    if (starting) {
      cancellingRef.current = false;
      committedRef.current = false;
      requestAnimationFrame(() => {
        inputRef.current?.focus();
        inputRef.current?.select();
      });
    } else if (!isEditing && restoreFocusRef.current && !disabled) {
      restoreFocusRef.current = false;
      chipRef.current?.focus();
    }
  }, [isEditing, disabled]);

  useEffect(() => {
    const input = inputRef.current;
    if (
      isEditing &&
      error &&
      !saving &&
      !disabled &&
      input &&
      (document.activeElement === document.body ||
        input.form?.contains(document.activeElement))
    )
      input.focus();
  }, [isEditing, error, saving, disabled]);

  const cancel = () => {
    cancellingRef.current = true;
    restoreFocusRef.current = true;
    onCancelEdit();
  };

  const saveName = async (rawName: string, restoreFocus = false) => {
    if (cancellingRef.current || committedRef.current || saving) return;
    committedRef.current = true;
    const trimmed = rawName.trim().replace(/\s+/g, ' ');
    if (trimmed === label) {
      restoreFocusRef.current = restoreFocus;
      onCancelEdit();
      return;
    }
    setError('');
    setSaving(true);
    try {
      restoreFocusRef.current = restoreFocus;
      await onRename(speakerId, trimmed);
    } catch (problem) {
      restoreFocusRef.current = false;
      committedRef.current = false;
      setError(problem instanceof Error ? problem.message : String(problem));
    } finally {
      setSaving(false);
    }
  };

  const runAction = async (action: () => Promise<void> | void) => {
    if (cancellingRef.current || committedRef.current || saving) return;
    committedRef.current = true;
    setError('');
    setSaving(true);
    try {
      restoreFocusRef.current = true;
      await action();
    } catch (problem) {
      restoreFocusRef.current = false;
      committedRef.current = false;
      setError(problem instanceof Error ? problem.message : String(problem));
    } finally {
      setSaving(false);
    }
  };

  if (isEditing) {
    const hasQuickLabels = !!quickLabels && quickLabels.length > 0;
    const hasMergeTargets =
      !!onMerge && !!mergeTargets && mergeTargets.length > 0;
    const hasJoined =
      !!onSplit && !!joinedSpeakers && joinedSpeakers.length > 0;
    const hasOptions = hasQuickLabels || hasMergeTargets || hasJoined;
    return (
      <form
        className="transcript-speaker-rename"
        onSubmit={(event) => {
          event.preventDefault();
          void saveName(draft, true);
        }}
        onKeyDown={(event) => {
          if (event.key === 'Escape') {
            event.preventDefault();
            cancel();
          }
        }}
        onBlur={(event) => {
          if (
            !event.currentTarget.contains(event.relatedTarget as Node | null)
          ) {
            void saveName(draft);
          }
        }}
      >
        <input
          ref={inputRef}
          type="text"
          value={draft}
          maxLength={80}
          disabled={disabled || saving}
          aria-label={`Speaker ${speakerId + 1} name`}
          placeholder={`Speaker ${speakerId + 1}`}
          aria-invalid={error ? true : undefined}
          aria-describedby={error ? errorId : undefined}
          onChange={(event) => setDraft(event.target.value)}
          onKeyDown={(event) => {
            if (
              event.key === 'Enter' &&
              (event.nativeEvent.isComposing || event.keyCode === 229)
            ) {
              event.preventDefault();
            }
          }}
        />
        <button
          type="submit"
          onMouseDown={(event) => event.preventDefault()}
          className="secondary-button"
          disabled={disabled || saving}
        >
          Save
        </button>
        <button
          type="button"
          className="secondary-button"
          disabled={disabled || saving}
          onMouseDown={(event) => {
            event.preventDefault();
          }}
          onClick={cancel}
        >
          Cancel
        </button>
        {hasOptions && (
          <div className="transcript-speaker-options">
            {hasQuickLabels && (
              <div
                className="transcript-speaker-option-row"
                role="group"
                aria-label="Quick speaker labels"
              >
                <span
                  className="transcript-speaker-option-label"
                  aria-hidden="true"
                >
                  Label as
                </span>
                <div className="transcript-speaker-option-chips">
                  {quickLabels.map((suggestion) => (
                    <button
                      key={suggestion}
                      type="button"
                      className="transcript-speaker-quick-chip"
                      disabled={disabled || saving}
                      onMouseDown={(event) => event.preventDefault()}
                      onClick={() => void saveName(suggestion, true)}
                    >
                      {suggestion}
                    </button>
                  ))}
                </div>
              </div>
            )}
            {hasMergeTargets && (
              <div
                className="transcript-speaker-option-row"
                role="group"
                aria-label="Same person as"
              >
                <span
                  className="transcript-speaker-option-label"
                  aria-hidden="true"
                >
                  Same person as
                </span>
                <div className="transcript-speaker-option-chips">
                  {mergeTargets.map((target) => (
                    <button
                      key={target.speakerId}
                      type="button"
                      className="transcript-speaker-quick-chip"
                      disabled={disabled || saving}
                      aria-label={`Same person as ${target.label}`}
                      onMouseDown={(event) => event.preventDefault()}
                      onClick={() =>
                        void runAction(() =>
                          onMerge(speakerId, target.speakerId),
                        )
                      }
                    >
                      {target.label}
                    </button>
                  ))}
                </div>
              </div>
            )}
            {hasJoined && (
              <div
                className="transcript-speaker-option-row"
                role="group"
                aria-label="Joined speakers"
              >
                <span
                  className="transcript-speaker-option-label"
                  aria-hidden="true"
                >
                  Joined here
                </span>
                <div className="transcript-speaker-option-chips">
                  {joinedSpeakers.map((joined) => (
                    <button
                      key={joined.speakerId}
                      type="button"
                      className="transcript-speaker-quick-chip"
                      disabled={disabled || saving}
                      onMouseDown={(event) => event.preventDefault()}
                      onClick={() =>
                        void runAction(() => onSplit(joined.speakerId))
                      }
                    >
                      Split {joined.label}
                    </button>
                  ))}
                </div>
              </div>
            )}
          </div>
        )}
        {error && (
          <span id={errorId} className="transcript-speaker-error" role="alert">
            {error}
          </span>
        )}
      </form>
    );
  }

  return (
    <button
      ref={chipRef}
      type="button"
      className="transcript-speaker-chip"
      disabled={disabled}
      aria-label={`Rename ${accessibleLabel}`}
      title="Rename speaker"
      onClick={onStartEdit}
    >
      <strong>{label}</strong>
      <Pencil size={11} aria-hidden="true" />
    </button>
  );
}
