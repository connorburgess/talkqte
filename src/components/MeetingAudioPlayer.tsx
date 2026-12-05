import { Pause, Play } from 'lucide-react';
import { useEffect, useId, useMemo, useRef, useState } from 'react';
import {
  failure,
  keptMeetingAudio,
  type AudioPart,
  type AudioTrackName,
} from '../lib/meetingHistory';
import { clockTime } from '../lib/types';

type Choice = AudioTrackName | 'both';

export interface AudioSeekRequest {
  action?: 'play' | 'pause';
  atMs: number;
  endMs: number | null;
  turnId: string | null;
  request: number;
}

export interface AudioPlaybackState {
  playing: boolean;
  positionMs: number;
  activeTurnId: string | null;
}

interface PlaybackRange {
  endMs: number | null;
  turnId: string | null;
}

const POLL_MS = 150;

/** Plays a kept meeting's local audio recording, kept only on this Mac.
 * Each track streams through its own media element, so an hour is never
 * decoded whole (an hour decodes to about 690 MB of samples per track);
 * "Both" plays the two together, kept in step. `seek` asks it to play a
 * bounded turn range or toggle pause on that turn. */
export function MeetingAudioPlayer({
  meetingId,
  parts,
  seek,
  onPlaybackChange,
}: {
  meetingId: string;
  parts: AudioPart[];
  seek: AudioSeekRequest | null;
  onPlaybackChange?: (playback: AudioPlaybackState) => void;
}) {
  const id = useId();
  const has = (track: AudioTrackName) =>
    parts.some((part) => part.tracks.some((t) => t.track === track));
  const both = has('microphone') && has('call');
  const [choice, setChoice] = useState<Choice>(
    both ? 'both' : has('microphone') ? 'microphone' : 'call',
  );
  const [playing, setPlaying] = useState(false);
  const [positionMs, setPositionMs] = useState(0);
  const [activeTurnId, setActiveTurnId] = useState<string | null>(null);
  const [busy, setBusy] = useState(false);
  const [error, setError] = useState('');
  const elements = useRef<Record<AudioTrackName, HTMLAudioElement | null>>({
    microphone: null,
    call: null,
  });
  const urls = useRef(new Map<string, string>());
  const current = useRef<{ part: number; tracks: AudioTrackName[] } | null>(
    null,
  );
  const activeRange = useRef<PlaybackRange | null>(null);
  const onPlaybackRef = useRef(onPlaybackChange);
  onPlaybackRef.current = onPlaybackChange;
  const generation = useRef(0);
  const totalMs = useMemo(
    () =>
      Math.max(
        0,
        ...parts.map(
          (part) =>
            part.offsetMs +
            Math.max(0, ...part.tracks.map((track) => track.durationMs)),
        ),
      ),
    [parts],
  );

  // One element per track, made once, released with the player.
  useEffect(() => {
    const made = {
      microphone: new Audio(),
      call: new Audio(),
    };
    elements.current = made;
    const cache = urls.current;
    return () => {
      generation.current += 1;
      activeRange.current = null;
      for (const element of Object.values(made)) {
        element.pause();
        element.removeAttribute('src');
      }
      for (const url of cache.values()) URL.revokeObjectURL(url);
      cache.clear();
    };
  }, [meetingId]);

  useEffect(() => {
    onPlaybackRef.current?.({ playing, positionMs, activeTurnId });
  }, [playing, positionMs, activeTurnId]);

  const url = async (part: number, track: AudioTrackName, gen: number) => {
    const key = `${part}:${track}`;
    const cached = urls.current.get(key);
    if (cached) return cached;
    const bytes = await keptMeetingAudio(meetingId, part, track);
    const made = URL.createObjectURL(new Blob([bytes], { type: 'audio/aac' }));
    if (generation.current !== gen) {
      URL.revokeObjectURL(made);
      return null;
    }
    urls.current.set(key, made);
    return made;
  };

  const tracksFor = (part: AudioPart, which: Choice): AudioTrackName[] =>
    part.tracks
      .map((track) => track.track)
      .filter((track) => which === 'both' || track === which);

  const clearRange = () => {
    activeRange.current = null;
    setActiveTurnId(null);
  };

  const stop = (clear = true) => {
    generation.current += 1;
    for (const element of Object.values(elements.current)) element?.pause();
    if (clear) clearRange();
    setPlaying(false);
  };

  const playAt = async (
    atMs: number,
    which: Choice = choice,
    range?: PlaybackRange | null,
  ) => {
    if (range !== undefined) {
      activeRange.current = range;
      setActiveTurnId(range?.turnId ?? null);
    }
    const part =
      [...parts].reverse().find((candidate) => candidate.offsetMs <= atMs) ??
      parts[0];
    if (!part) return;
    const tracks = tracksFor(part, which);
    if (tracks.length === 0) return;
    const gen = ++generation.current;
    setBusy(true);
    setError('');
    try {
      for (const element of Object.values(elements.current)) element?.pause();
      const at = Math.max(0, atMs - part.offsetMs) / 1000;
      for (const track of tracks) {
        const element = elements.current[track];
        const src = await url(part.part, track, gen);
        if (!src || !element || generation.current !== gen) return;
        if (element.src !== src) element.src = src;
        element.currentTime = at;
      }
      current.current = { part: part.part, tracks };
      setPositionMs(part.offsetMs + at * 1000);
      await Promise.all(tracks.map((track) => elements.current[track]!.play()));
      if (generation.current === gen) setPlaying(true);
    } catch (e) {
      if (generation.current === gen) {
        clearRange();
        setPlaying(false);
        setError(failure(e, 'This audio could not be played.'));
      }
    } finally {
      if (generation.current === gen) setBusy(false);
    }
  };

  // The first playing track leads: it moves the position, keeps the other
  // in step, stops at a bounded turn's end, and moves on to the next part at
  // part end during continuous playback.
  useEffect(() => {
    if (!playing) return;
    const timer = window.setInterval(() => {
      const now = current.current;
      if (!now) return;
      const part = parts.find((candidate) => candidate.part === now.part);
      const [lead, ...rest] = now.tracks.map((t) => elements.current[t]!);
      if (!part || !lead) return;
      const posMs = part.offsetMs + lead.currentTime * 1000;
      const range = activeRange.current;
      if (range?.endMs != null && posMs >= range.endMs) {
        for (const element of Object.values(elements.current)) element?.pause();
        setPositionMs(Math.min(range.endMs, totalMs));
        clearRange();
        setPlaying(false);
        return;
      }
      setPositionMs(posMs);
      for (const other of rest)
        if (Math.abs(other.currentTime - lead.currentTime) > 0.1)
          other.currentTime = lead.currentTime;
      if (lead.ended) {
        const next = parts.find(
          (candidate) => candidate.offsetMs > part.offsetMs,
        );
        if (next && (range?.endMs == null || next.offsetMs < range.endMs)) {
          void playAt(next.offsetMs);
        } else {
          for (const element of Object.values(elements.current))
            element?.pause();
          setPositionMs(posMs);
          if (range?.endMs != null) {
            setError(
              'The selected audio ended before the replay boundary. Use Audio Play to check what is available.',
            );
          }
          clearRange();
          setPlaying(false);
        }
      }
    }, POLL_MS);
    return () => window.clearInterval(timer);
    // playAt reads the latest parts and choice on each call.
    // eslint-disable-next-line react-hooks/exhaustive-deps
  }, [playing, parts, totalMs]);

  // A transcript turn's time plays that turn or pauses it if already active.
  useEffect(() => {
    if (!seek) return;
    if (seek.action === 'pause') {
      stop(true);
      return;
    }
    void playAt(seek.atMs, choice, {
      endMs: seek.endMs,
      turnId: seek.turnId,
    });
    // eslint-disable-next-line react-hooks/exhaustive-deps
  }, [seek?.request]);

  return (
    <section
      className="history-section meeting-audio"
      aria-labelledby={`${id}-heading`}
    >
      <div className="history-section-head">
        <h2 id={`${id}-heading`}>Audio</h2>
      </div>
      <p className="history-help" id={`${id}-help`}>
        Kept only on this Mac. Click a turn&apos;s time to play that turn.
      </p>
      <div className="meeting-audio-controls">
        <button
          type="button"
          className="secondary-button"
          aria-describedby={`${id}-help`}
          disabled={busy}
          onClick={() =>
            playing ? stop(true) : void playAt(positionMs, choice, null)
          }
        >
          {playing ? (
            <Pause size={15} aria-hidden="true" />
          ) : (
            <Play size={15} aria-hidden="true" />
          )}
          {playing ? 'Pause' : 'Play'}
        </button>
        <input
          type="range"
          aria-label="Position"
          aria-valuetext={`${clockTime(positionMs)} of ${clockTime(totalMs)}`}
          min={0}
          max={totalMs}
          step={1000}
          value={Math.min(positionMs, totalMs)}
          onChange={(event) => {
            const at = Number(event.target.value);
            clearRange();
            setPositionMs(at);
            if (playing) void playAt(at, choice, null);
          }}
        />
        <span className="meeting-audio-time">
          {clockTime(positionMs)} / {clockTime(totalMs)}
        </span>
        <label className="meeting-audio-track">
          Track
          <select
            value={choice}
            disabled={busy}
            onChange={(event) => {
              const next = event.target.value as Choice;
              setChoice(next);
              if (playing) void playAt(positionMs, next);
            }}
          >
            {has('microphone') && (
              <option value="microphone">Microphone</option>
            )}
            {has('call') && <option value="call">Call</option>}
            {both && <option value="both">Both, mixed</option>}
          </select>
        </label>
      </div>
      {error && <p role="alert">{error}</p>}
    </section>
  );
}
