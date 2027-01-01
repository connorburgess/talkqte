import { useEffect, useId, useState } from 'react';
import {
  providerPreferences,
  setCueRunningList,
  setCueUtterances,
  setLiveList,
  watchPreviewPreferences,
  type ProviderPreferences,
} from '../lib/providerKeys';

function message(error: unknown, fallback: string) {
  if (error instanceof Error && error.message) return error.message;
  return typeof error === 'string' && error ? error : fallback;
}

/** Settings → Cues & companion: what the requests to the chosen cue service
 * carry, and whether it also keeps the live list. The service and its models
 * are chosen in Providers & keys (ProviderKeys.tsx); each change here reads
 * back only its own three choices, so the two never overwrite each other. */
export function CueRequestSettings({
  onPreferencesChange,
}: {
  onPreferencesChange?: () => void;
}) {
  const id = useId();
  const [prefs, setPrefs] = useState<ProviderPreferences | null>(null);
  const [unread, setUnread] = useState(false);
  const [busy, setBusy] = useState(false);

  useEffect(() => {
    let live = true;
    const receive = (next: ProviderPreferences) => {
      if (!live) return;
      setPrefs(next);
      setUnread(false);
    };
    providerPreferences().then(receive, () => live && setUnread(true));
    const stopPreview = watchPreviewPreferences(receive);
    return () => {
      live = false;
      stopPreview();
    };
  }, []);

  const [listNote, setListNote] = useState('');
  const [listError, setListError] = useState('');
  const changeRunningList = async (on: boolean) => {
    setBusy(true);
    setListError('');
    setListNote('');
    try {
      const updated = await setCueRunningList(on);
      setPrefs(updated);
      onPreferencesChange?.();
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
      setPrefs(updated);
      onPreferencesChange?.();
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
      setPrefs(updated);
      onPreferencesChange?.();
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

  return (
    <section className="setting" aria-labelledby={`${id}-title`}>
      <div>
        <h3 className="setting-heading" id={`${id}-title`}>
          Requests to your cue service
        </h3>
        {unread && (
          <p id={`${id}-unread`}>
            These can’t be changed just now: TalkQTE could not read them, so
            each may be on or off. Leave Settings and open it again to retry.
          </p>
        )}
        <label className="processing-option setting-option">
          <input
            type="checkbox"
            checked={prefs?.cueRunningList ?? !unread}
            disabled={!prefs || busy}
            aria-describedby={`${unread ? `${id}-unread ` : ''}${id}-running-list-help ${id}-running-list-more${listError ? ` ${id}-running-list-error` : ''}`}
            onChange={(event) => void changeRunningList(event.target.checked)}
          />
          <span>Send a running list of earlier key lines</span>
        </label>
        <p id={`${id}-running-list-help`} className="small muted">
          On by default. Each cue request also carries up to 8 earlier key lines
          from the session.
        </p>
        <details className="settings-more setting-option-more">
          <summary>What is sent</summary>
          <p id={`${id}-running-list-more`}>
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
            className="call-prompt-setting-error"
            role="alert"
          >
            {listError}
          </p>
        ) : (
          listNote && (
            <p className="small muted setting-option-more" role="status">
              {listNote}
            </p>
          )
        )}
        <label className="processing-option setting-option">
          <input
            type="checkbox"
            checked={prefs?.cueUtterances ?? !unread}
            disabled={!prefs || busy}
            aria-describedby={`${unread ? `${id}-unread ` : ''}${id}-join-help${joinError ? ` ${id}-join-error` : ''}`}
            onChange={(event) => void changeUtterances(event.target.checked)}
          />
          <span>Join each speaker's split lines</span>
        </label>
        <p id={`${id}-join-help`} className="small muted">
          On by default. Transcription often splits one sentence across lines;
          cue requests join them so the model reads whole sentences. The same
          lines are sent either way.
        </p>
        {joinError ? (
          <p
            id={`${id}-join-error`}
            className="call-prompt-setting-error"
            role="alert"
          >
            {joinError}
          </p>
        ) : (
          joinNote && (
            <p className="small muted setting-option-more" role="status">
              {joinNote}
            </p>
          )
        )}
        <label className="processing-option setting-option">
          <input
            type="checkbox"
            data-testid="live-list-setting"
            checked={prefs?.liveList ?? !unread}
            disabled={!prefs || busy}
            aria-describedby={`${unread ? `${id}-unread ` : ''}${id}-live-list-help ${id}-live-list-more${liveListError ? ` ${id}-live-list-error` : ''}`}
            onChange={(event) => void changeLiveList(event.target.checked)}
          />
          <span>Keep a quiet live list</span>
        </label>
        <p id={`${id}-live-list-help`} className="small muted">
          On by default. About once a minute, a separate request keeps the
          topics talked about, without interrupting.
        </p>
        <details className="settings-more setting-option-more">
          <summary>What is sent</summary>
          <p id={`${id}-live-list-more`}>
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
            className="call-prompt-setting-error"
            role="alert"
          >
            {liveListError}
          </p>
        ) : (
          liveListNote && (
            <p className="small muted setting-option-more" role="status">
              {liveListNote}
            </p>
          )
        )}
      </div>
    </section>
  );
}
