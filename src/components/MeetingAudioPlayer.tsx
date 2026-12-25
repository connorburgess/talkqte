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
  /** Null plays on, but only from a moment that can be heard. */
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
  /** Start at this moment or not at all, never in a later part. */
  exact?: boolean;
}

type Index = ReturnType<typeof frameIndex>;
// At the recorder's 16 kHz, five AAC frames span 320 ms, an integer
// number of output samples even at 44.1 kHz. Decode and schedule on
// that grid so resampling starts at the same phase across joins.
const gridFrames = 5;
const gridSeconds = (gridFrames * 1024) / 16000;
const gridsPerPiece = 26;
function nextBoundary(seconds: number) {
  // Round down before advancing 130 frames. Even after an arbitrary
  // seek the first piece is at least eight seconds unless it ends playback.
  return (
    (Math.floor(seconds / gridSeconds + 1e-9) + gridsPerPiece) * gridSeconds
  );
}
const fade = 0.005;
async function decode(
  ctx: AudioContext,
  index: Index,
  offset: number,
  duration: number,
) {
  const { rate, offsets, buffer } = index;
  const frame = 1024 / rate;
  const grid = gridFrames * frame;
  const first = Math.max(
    0,
    (Math.floor(offset / grid + 1e-9) - 1) * gridFrames,
  );
  const end = Math.min(
    offsets.length - 1,
    (Math.ceil((offset + duration) / grid - 1e-9) + 1) * gridFrames,
  );
  // Some decoders discard startup samples (132 ms in WebKit). Supply
  // five sacrificial frames even at the beginning of a recording.
  const head = new Uint8Array(
    buffer,
    offsets[first],
    offsets[first + 1] - offsets[first],
  );
  const padded = new Uint8Array(
    gridFrames * head.length + offsets[end] - offsets[first],
  );
  for (let i = 0; i < gridFrames; i++) padded.set(head, i * head.length);
  padded.set(
    new Uint8Array(buffer, offsets[first], offsets[end] - offsets[first]),
    gridFrames * head.length,
  );
  const full = await ctx.decodeAudioData(padded.buffer);
  // Count backwards from the known end, leaving silence at the front
  // if the decoder discarded more than the preroll.
  const startSample = Math.round(offset * ctx.sampleRate);
  const count = Math.round((offset + duration) * ctx.sampleRate) - startSample;
  const from =
    full.length - Math.round(end * frame * ctx.sampleRate) + startSample;
  const pcm = ctx.createBuffer(full.numberOfChannels, count, ctx.sampleRate);
  for (let c = 0; c < pcm.numberOfChannels; c++) {
    if (from + count > 0)
      pcm.copyToChannel(
        full.getChannelData(c).subarray(Math.max(0, from), from + count),
        c,
        Math.max(0, -from),
      );
  }
  return pcm;
}
type CachedTrack = {
  index: Promise<Index>;
  loading: AbortController | null;
};

function discardUnfinished(cache: Map<string, CachedTrack>) {
  for (const [key, entry] of cache) {
    if (!entry.loading) continue;
    cache.delete(key);
    entry.loading.abort();
  }
}

function indexedTrack(bytes: ArrayBuffer, signal: AbortSignal): Promise<Index> {
  return new Promise((resolve, reject) => {
    // A native read already in flight can still reply after we leave or time out.
    if (signal.aborted) {
      reject(new Error('Audio preparation cancelled.'));
      return;
    }
    const worker = new Worker(
      new URL('../lib/indexAac.worker.ts', import.meta.url),
      { type: 'module' },
    );
    signal.addEventListener(
      'abort',
      () => {
        worker.terminate();
        reject(new Error('Audio preparation cancelled.'));
      },
      { once: true },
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
  const errorBox = useRef<HTMLParagraphElement>(null);
  const suspending = useRef<{ ctx: AudioContext; done: Promise<void> } | null>(
    null,
  );
  const idleTimer = useRef<number | undefined>(undefined);
  const replay = useRef(false);
  const interruptedTurn = useRef<{ atMs: number; range: PlaybackRange } | null>(
    null,
  );
  const ctxRef = useRef<AudioContext | null>(null);
  const cache = useRef(new Map<string, CachedTrack>());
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
      window.clearTimeout(idleTimer.current);
      discardUnfinished(cache.current);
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
    const idle = ctxRef.current;
    window.clearTimeout(idleTimer.current);
    idleTimer.current = window.setTimeout(
      () => {
        if (
          idle &&
          idle === ctxRef.current &&
          !cancel.current &&
          idle.state === 'running'
        ) {
          const done = idle.suspend().catch(() => {
            if (idle === ctxRef.current && !cancel.current) {
              ctxRef.current = null;
              void idle.close();
            }
          });
          suspending.current = { ctx: idle, done };
          void done.then(() => {
            if (suspending.current?.done === done) suspending.current = null;
          });
        }
      },
      Math.ceil(fade * 1000) + 10,
    );
  };
  const pauseOrCancel = () => {
    stop();
    // A fresh Play must not wait on preparation the listener cancelled.
    if (busy) discardUnfinished(cache.current);
  };
  const playAt = async (
    atMs: number,
    which: Choice = choice,
    range = activeRange.current,
    onFreshClock = false,
  ) => {
    stop(false);
    window.clearTimeout(idleTimer.current);
    interruptedTurn.current = null;
    replay.current = false;
    activeRange.current = range;
    setActiveTurnId(range?.turnId ?? null);
    setError('');
    setBusy(true);
    setPositionMs(atMs);
    const nodes = new Set<AudioBufferSourceNode>();
    let cancelled = false,
      timer = 0;
    let gain: GainNode | undefined;
    const interrupt = (loading = false) => {
      if (cancelled) return;
      stop();
      // Ordinary jumps share work. A retry must not await a timed-out load.
      if (loading) discardUnfinished(cache.current);
      if (range) interruptedTurn.current = { atMs, range };
      const old = ctxRef.current;
      ctxRef.current = null;
      if (old && old.state !== 'closed') void old.close();
      setError(
        loading
          ? 'Audio took too long to load. Try Play again.'
          : 'Audio was interrupted. Try Play again.',
      );
    };
    // A suspended clock can report "running" after resume() and never move
    // (seen in WebKit on Linux). Nothing has been heard yet, so start the
    // same request on a fresh clock, once. If that sticks, it is reported.
    const restartOnFreshClock = () => {
      stop(false);
      const old = ctxRef.current;
      ctxRef.current = null;
      if (old && old.state !== 'closed') void old.close();
      void playAt(atMs, which, range, true);
    };
    const timeout = window.setTimeout(() => interrupt(true), 15000);
    cancel.current = () => {
      cancelled = true;
      window.clearTimeout(timeout);
      window.clearInterval(timer);
      const ctx = ctxRef.current;
      if (ctx) {
        ctx.removeEventListener('statechange', checkState);
      }
      const now = ctx?.currentTime ?? 0;
      if (gain) {
        gain.gain.cancelScheduledValues(now);
        gain.gain.setValueAtTime(gain.gain.value, now);
        gain.gain.linearRampToValueAtTime(0, now + fade);
      }
      for (const node of nodes) {
        node.onended = null;
        node.stop(now + fade);
      }
      nodes.clear();
    };
    function checkState() {
      if (ctxRef.current?.state !== 'running') interrupt();
    }
    try {
      const last = ctxRef.current;
      const restarting =
        !onFreshClock &&
        last !== null &&
        (last.state === 'suspended' || suspending.current?.ctx === last);
      const ctx = (ctxRef.current ??= new AudioContext());
      // Resume in the gesture even if an earlier Pause has not landed.
      const pending = suspending.current;
      await ctx.resume();
      if (pending?.ctx === ctx) {
        await pending.done;
        if (cancelled) return;
        if (ctx.state !== 'running') await ctx.resume();
      }
      if (cancelled) return;
      ctx.addEventListener('statechange', checkState);
      const part =
        [...parts].reverse().find((p) => p.offsetMs <= atMs) ?? parts[0];
      const next = parts.find((p) => p.offsetMs > part.offsetMs);
      const tracks = part.tracks.filter(
        (t) => which === 'both' || which === t.track,
      );
      const loaded = await Promise.all(
        tracks.map(async ({ track, durationMs }) => {
          const key = part.part + ':' + track;
          let entry = cache.current.get(key);
          if (!entry) {
            const loading = new AbortController();
            entry = {
              loading,
              index: keptMeetingAudio(meetingId, part.part, track).then(
                (bytes) => indexedTrack(bytes, loading.signal),
              ),
            };
            cache.current.set(key, entry);
          }
          try {
            const index = await entry.index;
            entry.loading = null;
            const length = ((index.offsets.length - 1) * 1024) / index.rate;
            return {
              index,
              track,
              length: durationMs ? Math.min(durationMs / 1000, length) : length,
              failed: false,
            };
          } catch {
            if (cache.current.get(key) === entry) cache.current.delete(key);
            if (!cancelled)
              setError(
                (track === 'call' ? 'Call' : 'Microphone') +
                  ' audio could not be decoded.',
              );
          }
        }),
      );
      if (cancelled) return;
      const available = loaded.filter((t) => t !== undefined);
      const silentFrom = Math.max(0, ...available.map((t) => t.length));
      if (
        range?.exact &&
        (available.length > 0 || !tracks.length) &&
        (atMs < part.offsetMs || atMs - part.offsetMs >= silentFrom * 1000)
      ) {
        stop();
        const name = { microphone: 'Microphone', call: 'Call', both: '' }[
          which
        ];
        const other = part.tracks.some(
          (t) => t.track !== which && atMs < part.offsetMs + t.durationMs,
        );
        const none = name
          ? `${name} has no audio at ${clockTime(atMs)}.` +
            (other ? ' Choose another track.' : '')
          : `No audio can be played at ${clockTime(atMs)}.`;
        // After any track that could not be decoded.
        setError((shown) => [shown, none].filter(Boolean).join(' '));
        requestAnimationFrame(() =>
          errorBox.current?.scrollIntoView({ block: 'nearest' }),
        );
        return;
      }
      if (!available.length)
        throw new Error('No playable audio for this track.');
      const base = part.offsetMs / 1000;
      const start = Math.max(0, atMs / 1000 - base);
      const limit =
        Math.min(range?.endMs ?? Infinity, next?.offsetMs ?? Infinity) / 1000 -
        base;
      const end = Math.min(limit, Math.max(...available.map((t) => t.length)));
      let cursor = start,
        origin: number | undefined;
      const warnAt = (position: number) => {
        const broken = available.filter(
          (t) => t.index.interrupted && position >= t.length,
        );
        if (!broken.length) return false;
        setError(
          broken
            .map(
              (t) =>
                (t.track === 'call' ? 'Call' : 'Microphone') +
                ' audio cannot be played from ' +
                clockTime(Math.round((base + t.length) * 1000)) +
                '.',
            )
            .join(' '),
        );
        return true;
      };
      const finish = () => {
        if (next && next.offsetMs < (range?.endMs ?? Infinity)) {
          void playAt(
            next.offsetMs,
            which,
            range && { ...range, exact: false },
          );
          return;
        }
        stop();
        setPositionMs(Math.round((base + end) * 1000));
        replay.current =
          !next && end >= Math.max(...available.map((t) => t.length));
        if (warnAt(end)) return;
        if (range?.endMs != null && end + 0.001 < limit)
          setError(
            'The selected audio ended before the replay boundary. Use Audio Play to check what is available.',
          );
      };
      if (start >= end) {
        finish();
        return;
      }
      const output = ctx.createGain();
      gain = output;
      output.connect(ctx.destination);
      let outstanding = 0,
        filling = false;
      // Refill on ended events. Background UI timer throttling does not
      // decide when the next pair is decoded or scheduled.
      const pump = async () => {
        if (filling || cancelled) return;
        filling = true;
        try {
          while (
            cursor + 0.5 / ctx.sampleRate < end &&
            outstanding < 3 &&
            !cancelled
          ) {
            const until = Math.min(end, nextBoundary(cursor));
            const decoded = await Promise.all(
              available.map(async (t) => {
                const duration = Math.min(until, t.length) - cursor;
                if (t.failed || duration < 0.5 / ctx.sampleRate) return;
                try {
                  return await decode(ctx, t.index, cursor, duration);
                } catch {
                  t.failed = true;
                  if (!cancelled)
                    setError(
                      (t.track === 'call' ? 'Call' : 'Microphone') +
                        ' audio could not be decoded.',
                    );
                }
              }),
            );
            if (cancelled) return;
            const ready = decoded.filter((d) => d !== undefined);
            if (!ready.length)
              throw new Error('No playable audio for this track.');
            if (origin === undefined) {
              origin =
                Math.round((ctx.currentTime + 0.05) * ctx.sampleRate) /
                ctx.sampleRate;
              const ramp = Math.min(fade, (end - start) / 2);
              output.gain.setValueAtTime(0, origin);
              output.gain.linearRampToValueAtTime(1, origin + ramp);
              output.gain.setValueAtTime(1, origin + end - start - ramp);
              output.gain.linearRampToValueAtTime(0, origin + end - start);
              window.clearTimeout(timeout);
              setPlaying(true);
              setBusy(false);
              let previous = ctx.currentTime,
                moved = false,
                lastProgress = performance.now();
              timer = window.setInterval(() => {
                if (previous !== ctx.currentTime) {
                  moved = true;
                  lastProgress = performance.now();
                }
                if (performance.now() - lastProgress > 2500)
                  return restarting && !moved
                    ? restartOnFreshClock()
                    : interrupt();
                previous = ctx.currentTime;
                const elapsed = Math.max(0, ctx.currentTime - origin!);
                warnAt(start + elapsed);
                setPositionMs(
                  Math.round((base + Math.min(end, start + elapsed)) * 1000),
                );
              }, 100);
            }
            const elapsedSamples =
              Math.round(cursor * ctx.sampleRate) -
              Math.round(start * ctx.sampleRate);
            const when =
              (Math.round(origin * ctx.sampleRate) + elapsedSamples) /
              ctx.sampleRate;
            if (when < ctx.currentTime)
              throw new Error('Audio decoding fell behind. Try Play again.');
            outstanding++;
            let remaining = ready.length;
            cursor = until;
            for (const pcm of ready) {
              const node = ctx.createBufferSource();
              node.buffer = pcm;
              node.connect(output);
              nodes.add(node);
              node.onended = () => {
                nodes.delete(node);
                node.disconnect();
                if (cancelled || --remaining) return;
                outstanding--;
                if (
                  !outstanding &&
                  cursor + 0.5 / ctx.sampleRate >= end &&
                  !filling
                )
                  finish();
                else void pump();
              };
              node.start(when);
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
      pauseOrCancel();
      return;
    }
    void playAt(seek.atMs, choice, {
      endMs: seek.endMs,
      turnId: seek.turnId,
      exact: seek.endMs === null,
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
            playing || busy
              ? pauseOrCancel()
              : interruptedTurn.current
                ? void playAt(
                    interruptedTurn.current.atMs,
                    choice,
                    interruptedTurn.current.range,
                  )
                : void playAt(
                    replay.current || positionMs >= totalMs ? 0 : positionMs,
                    choice,
                    null,
                  )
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
            interruptedTurn.current = null;
            replay.current = false;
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
              setError('');
              const range = activeRange.current;
              if (playing || busy)
                void playAt(
                  positionMs,
                  next,
                  range && { ...range, exact: range.endMs === null },
                );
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
      {error && (
        <p role="alert" ref={errorBox}>
          {error}
        </p>
      )}
    </section>
  );
}
