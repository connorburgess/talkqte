import type { frameIndex } from '../lib/indexAac';
import { Pause, Play } from 'lucide-react';
import { useEffect, useId, useMemo, useRef, useState } from 'react';
import {
  failure,
  keptMeetingAudio,
  type AudioPart,
  type AudioTrackName,
} from '../lib/meetingHistory';
import { clockTime } from '../lib/types';
import { thisDevice, usePlatform } from '../lib/platform';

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

type Index = ReturnType<typeof frameIndex>;
const piece = 8.192;
async function decode(
  ctx: AudioContext,
  index: Index,
  offset: number,
  duration: number,
) {
  const { rate, offsets, buffer } = index;
  const frame = 1024 / rate;
  const first = Math.max(0, Math.floor(offset / frame) - 6);
  const end = Math.min(
    offsets.length - 1,
    Math.ceil((offset + duration) / frame) + 3,
  );
  if (first >= end) throw new Error('No frames');
  const pcm = await ctx.decodeAudioData(
    buffer.slice(offsets[first], offsets[end]),
  );
  const skip = offset - first * frame;
  if (pcm.duration + 1 / ctx.sampleRate < skip + duration)
    throw new Error('Short decode');
  return { pcm, skip };
}
function indexedTrack(bytes: ArrayBuffer): Promise<Index> {
  return new Promise((resolve, reject) => {
    const worker = new Worker(
      new URL('../lib/indexAac.worker.ts', import.meta.url),
      { type: 'module' },
    );
    worker.onmessage = ({ data }: MessageEvent<Index | string>) => {
      worker.terminate();
      if (typeof data === 'string') reject(new Error(data));
      else resolve(data);
    };
    worker.onerror = () => {
      worker.terminate();
      reject(new Error('Could not prepare this audio track.'));
    };
    worker.postMessage(bytes, [bytes]);
  });
}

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
  const platform = usePlatform();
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
  const ctxRef = useRef<AudioContext | null>(null);
  const cache = useRef(new Map<string, Promise<Index>>());
  const cancel = useRef<(() => void) | null>(null);
  const activeRange = useRef<PlaybackRange | null>(null);
  const onPlaybackRef = useRef(onPlaybackChange);
  onPlaybackRef.current = onPlaybackChange;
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

  useEffect(
    () => () => {
      cancel.current?.();
      cache.current.clear();
      void ctxRef.current?.close();
      ctxRef.current = null;
    },
    [meetingId],
  );
  useEffect(() => {
    onPlaybackRef.current?.({ playing, positionMs, activeTurnId });
  }, [playing, positionMs, activeTurnId]);
  const clearRange = () => {
    activeRange.current = null;
    setActiveTurnId(null);
  };
  const stop = (clear = true) => {
    cancel.current?.();
    cancel.current = null;
    if (clear) clearRange();
    setBusy(false);
    setPlaying(false);
  };
  const playAt = async (
    atMs: number,
    which: Choice = choice,
    range = activeRange.current,
  ) => {
    stop(false);
    activeRange.current = range;
    setActiveTurnId(range?.turnId ?? null);
    setError('');
    setBusy(true);
    setPositionMs(atMs);
    const nodes = new Set<AudioBufferSourceNode>();
    let cancelled = false,
      timer = 0;
    cancel.current = () => {
      cancelled = true;
      window.clearInterval(timer);
      for (const node of nodes) {
        node.onended = null;
        node.stop();
        node.disconnect();
      }
      nodes.clear();
    };
    try {
      const ctx = (ctxRef.current ??= new AudioContext());
      await ctx.resume();
      if (cancelled) return;
      const start = atMs / 1000,
        end = Math.min(totalMs, range?.endMs ?? totalMs) / 1000;
      let cursor = start,
        origin: number | undefined;
      const failed = new Set<string>();
      const position = () =>
        origin === undefined
          ? start
          : Math.min(end, start + Math.max(0, ctx.currentTime - origin));
      // Queue three pieces, then refill on the audio graph's ended events.
      // The UI timer never schedules audio.
      let outstanding = 0;
      let filling = false;
      const pump = async () => {
        if (filling || cancelled) return;
        filling = true;
        try {
          while (cursor < end && outstanding < 3 && !cancelled) {
            const part = [...parts]
              .reverse()
              .find((p) => p.offsetMs <= cursor * 1000 + 0.01);
            if (!part) throw new Error('Audio part unavailable.');
            const offset = Math.max(0, cursor - part.offsetMs / 1000);
            const next = Math.min(
              end,
              cursor + piece,
              ...parts
                .filter((p) => p.offsetMs > cursor * 1000 + 0.01)
                .map((p) => p.offsetMs / 1000),
            );
            const decoded = await Promise.all(
              part.tracks.map(async ({ track, durationMs }) => {
                const key = part.part + ':' + track;
                const duration = Math.min(
                  next - cursor,
                  durationMs / 1000 - offset,
                );
                if (
                  (which !== 'both' && which !== track) ||
                  duration <= 0 ||
                  failed.has(key)
                )
                  return;
                try {
                  let pending = cache.current.get(key);
                  if (!pending) {
                    pending = keptMeetingAudio(
                      meetingId,
                      part.part,
                      track,
                    ).then(indexedTrack);
                    cache.current.set(key, pending);
                  }
                  const index = await pending;
                  if (cancelled) return;
                  return {
                    ...(await decode(ctx, index, offset, duration)),
                    duration,
                  };
                } catch (e) {
                  if (cancelled) return;
                  cache.current.delete(key);
                  failed.add(key);
                  const message =
                    (track === 'call' ? 'Call' : 'Microphone') +
                    ' audio could not be decoded.';
                  setError(message);
                  console.warn(
                    message,
                    e instanceof Error ? e.name : 'Unavailable',
                  );
                }
              }),
            );
            if (cancelled) return;
            const ready = decoded.filter((d) => d !== undefined);
            if (!ready.length)
              throw new Error('No playable audio for this track.');
            if (origin === undefined) {
              origin = ctx.currentTime + 0.05;
              setPlaying(true);
              setBusy(false);
              timer = window.setInterval(
                () => setPositionMs(position() * 1000),
                100,
              );
            }
            const when = origin + (cursor - start);
            if (when < ctx.currentTime)
              throw new Error('Audio decoding fell behind.');
            outstanding++;
            let remaining = ready.length;
            cursor = next;
            for (const { pcm, skip, duration } of ready) {
              const node = ctx.createBufferSource();
              node.buffer = pcm;
              node.connect(ctx.destination);
              nodes.add(node);
              node.onended = () => {
                nodes.delete(node);
                node.disconnect();
                if (cancelled || --remaining) return;
                outstanding--;
                if (!outstanding && cursor >= end && !filling) {
                  stop();
                  setPositionMs(end * 1000);
                } else void pump();
              };
              node.start(when, skip, duration);
            }
          }
        } catch (e) {
          if (!cancelled) {
            stop();
            setError(failure(e, 'Audio could not be played.'));
          }
        } finally {
          filling = false;
        }
      };
      if (start >= end) {
        stop();
        return;
      }
      await pump();
    } catch (e) {
      if (!cancelled) {
        stop();
        setError(failure(e, 'Audio could not start.'));
      }
    }
  };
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
        Kept only on {thisDevice(platform)}. Click a turn&apos;s time to play
        that turn.
      </p>
      <div className="meeting-audio-controls">
        <button
          type="button"
          className="secondary-button"
          aria-describedby={`${id}-help`}
          onClick={() =>
            playing || busy ? stop(true) : void playAt(positionMs, choice, null)
          }
        >
          {playing || busy ? (
            <Pause size={15} aria-hidden="true" />
          ) : (
            <Play size={15} aria-hidden="true" />
          )}
          {busy ? 'Cancel playback' : playing ? 'Pause' : 'Play'}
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
            if (playing || busy) void playAt(at, choice, null);
          }}
        />
        <span className="meeting-audio-time">
          {clockTime(positionMs)} / {clockTime(totalMs)}
        </span>
        <label className="meeting-audio-track">
          Track
          <select
            value={choice}

            onChange={(event) => {
              const next = event.target.value as Choice;
              setChoice(next);
              if (playing || busy) void playAt(positionMs, next);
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
