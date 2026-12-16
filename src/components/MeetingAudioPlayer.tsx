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

const POLL_MS = 150;
const PREPARE_TIMEOUT_MS = 15_000;
// Readiness can rise without any media event (loadeddata fires once per
// load and canplay only at HAVE_FUTURE_DATA), so it is also re-checked.
const READY_CHECK_MS = 50;
// "Both" keeps the follower track in step by nudging its playback rate,
// not by re-seeking it: a re-seek lands late in WebKit, so the gap kept
// swinging and every correction was an audible jump. The two heard tracks
// are kept within SYNC_DEAD_BAND_S, so the nudge starts at half of it
// (SYNC_NUDGE_FROM_S) and runs until the follower is back within
// SYNC_NUDGE_UNTIL_S, then plays at 1: a track that starts or drifts near
// the edge is pulled to the middle instead of sitting on the edge. Up to
// the re-seek limit its rate moves by SYNC_GAIN per second of gap, at most
// SYNC_MAX_NUDGE either way; past the limit (a real stall) it re-seeks once
// and goes back to nudging.
const SYNC_DEAD_BAND_S = 0.02;
const SYNC_NUDGE_FROM_S = SYNC_DEAD_BAND_S / 2;
const SYNC_NUDGE_UNTIL_S = 0.004;
const SYNC_RESEEK_S = 0.5;
const SYNC_MAX_NUDGE = 0.05;
const SYNC_GAIN = 2;
// The gap is averaged over this many polls so the nudge does not hunt.
const SYNC_SMOOTHING = 3;
// "Both" is silent until it is in step. Both play() calls run in one task,
// but each element's audio output starts on its own, so the two clocks can
// begin tens of ms apart (CI saw 80 ms) and, heard together, that is the
// echo and smear of the first click. Both start at SILENT_VOLUME; every
// SYNC_GATE_TICK_MS the follower is pulled in, faster than the audible
// nudge because nothing is heard yet (SYNC_GATE_GAIN, at most
// SYNC_GATE_MAX_NUDGE). A rate change reaches a Chromium element's clock
// about 100 ms late, and its clock can jump when it does, so one reading in
// the band while the follower is still sped up or slowed down is not in
// step: once within SYNC_NUDGE_FROM_S the follower goes back to rate 1, and
// both fade in together only after it has stayed there for
// SYNC_GATE_SETTLE_MS. The follower does not preserve pitch: Chromium's
// pitch-preserving time stretch sets its clock back 10 to 16 ms whenever a
// nudge begins or it becomes audible, enough to undo a nudge and cross the
// dead band, while plain resampling moves it smoothly. The cost is that a
// nudge of a few percent slightly raises or lowers the pitch of one track
// while it lasts. If the clocks never settle, favor hearing both voices
// over a perfect start. Leave time for the fade within the first second.
const SYNC_GATE_TICK_MS = 20;
const SYNC_GATE_GAIN = 10;
const SYNC_GATE_MAX_NUDGE = 0.25;
const SYNC_GATE_SETTLE_MS = 160;
const SYNC_GATE_LIMIT_MS = 850;
// How a track waits unheard: 80 dB down, which nobody hears, but not `muted`
// or volume 0. Chromium plays an element at volume 0 on a stand-in output
// with its own clock, and moves it to the real one when it becomes audible.
// Its clock then steps by tens of ms. Two elements mostly step alike but not
// always, so tracks the gate had held within 2 ms were 27 ms apart once
// heard. Kept above 0, the gate measures the clocks that will be heard.
const SILENT_VOLUME = 0.0001;
// A short fade in, so becoming audible is not itself a click.
const FADE_STEPS = 4;
const FADE_STEP_MS = 15;

function abortable<T>(work: Promise<T>, signal: AbortSignal): Promise<T> {
  return new Promise((resolve, reject) => {
    const cancelled = () => reject(signal.reason);
    if (signal.aborted) cancelled();
    else signal.addEventListener('abort', cancelled, { once: true });
    work.then(
      (value) => {
        signal.removeEventListener('abort', cancelled);
        resolve(value);
      },
      (error) => {
        signal.removeEventListener('abort', cancelled);
        reject(error);
      },
    );
  });
}

function mediaReady(
  element: HTMLAudioElement,
  ready: () => boolean,
  signal: AbortSignal,
) {
  return new Promise<void>((resolve, reject) => {
    const events = [
      'loadedmetadata',
      'loadeddata',
      'canplay',
      'seeked',
      'error',
    ];
    let timer = 0;
    const clean = () => {
      window.clearInterval(timer);
      for (const event of events) element.removeEventListener(event, check);
      signal.removeEventListener('abort', cancelled);
    };
    const cancelled = () => {
      clean();
      reject(signal.reason);
    };
    const check = () => {
      if (element.error) {
        clean();
        reject(new Error('This audio could not be loaded.'));
      } else if (ready()) {
        clean();
        resolve();
      }
    };
    if (signal.aborted) return cancelled();
    for (const event of events) element.addEventListener(event, check);
    signal.addEventListener('abort', cancelled, { once: true });
    timer = window.setInterval(check, READY_CHECK_MS);
    check();
  });
}

function indexedTrack(bytes: ArrayBuffer): Promise<Blob> {
  return new Promise((resolve, reject) => {
    const worker = new Worker(
      new URL('../lib/indexAac.worker.ts', import.meta.url),
      { type: 'module' },
    );
    worker.onmessage = ({ data }: MessageEvent<Blob | string>) => {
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
  const elements = useRef<Record<AudioTrackName, HTMLAudioElement | null>>({
    microphone: null,
    call: null,
  });
  const urls = useRef(new Map<string, Promise<string>>());
  const current = useRef<{ part: number; tracks: AudioTrackName[] } | null>(
    null,
  );
  const activeRange = useRef<PlaybackRange | null>(null);
  const onPlaybackRef = useRef(onPlaybackChange);
  onPlaybackRef.current = onPlaybackChange;
  const generation = useRef(0);
  const preparation = useRef<AbortController | null>(null);
  const gaps = useRef(new Map<HTMLAudioElement, number[]>());
  // The running start gate's timer, or null once both fades have begun.
  const gate = useRef<number | null>(null);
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
      preparation.current?.abort();
      activeRange.current = null;
      for (const element of Object.values(made)) {
        element.pause();
        element.removeAttribute('src');
        element.load();
      }
      for (const pending of cache.values())
        void pending.then(
          (url) => URL.revokeObjectURL(url),
          () => {},
        );
      cache.clear();
    };
  }, [meetingId]);

  useEffect(() => {
    onPlaybackRef.current?.({ playing, positionMs, activeTurnId });
  }, [playing, positionMs, activeTurnId]);

  // Share in-flight work across rapid seeks. A failed read can be retried.
  const url = (part: number, track: AudioTrackName) => {
    const key = `${part}:${track}`;
    const cache = urls.current;
    const cached = cache.get(key);
    if (cached) return cached;
    const pending = keptMeetingAudio(meetingId, part, track)
      .then(indexedTrack)
      .then((blob) => URL.createObjectURL(blob));
    cache.set(key, pending);
    void pending.catch(() => {
      if (cache.get(key) === pending) cache.delete(key);
    });
    return pending;
  };

  const tracksFor = (part: AudioPart, which: Choice): AudioTrackName[] =>
    part.tracks
      .map((track) => track.track)
      .filter((track) => which === 'both' || track === which);

  const clearRange = () => {
    activeRange.current = null;
    setActiveTurnId(null);
  };

  // A nudge never carries over into a new start, turn, part or Track.
  const resetRates = () => {
    gaps.current.clear();
    for (const element of Object.values(elements.current)) {
      if (!element) continue;
      element.playbackRate = 1;
      element.preservesPitch = true;
    }
  };

  // Nothing stays silent or faded into a new start, turn, part or Track.
  const resetAudible = () => {
    if (gate.current !== null) window.clearTimeout(gate.current);
    gate.current = null;
    for (const element of Object.values(elements.current)) {
      if (element) element.volume = 1;
    }
  };

  const fadeIn = (element: HTMLAudioElement, gen: number) => {
    const step = (index: number) => {
      if (generation.current !== gen) return;
      element.volume = Math.min(1, index / FADE_STEPS);
      if (index < FADE_STEPS)
        window.setTimeout(() => step(index + 1), FADE_STEP_MS);
    };
    step(1);
  };

  // The start gate for "Both": see SYNC_GATE_TICK_MS. A gap past the
  // re-seek limit (a track that did not start) is re-seeked once, unheard.
  const holdUntilInStep = (
    lead: HTMLAudioElement,
    follower: HTMLAudioElement,
    gen: number,
  ) => {
    const began = performance.now();
    let reseeked = false;
    const release = () => {
      gate.current = null;
      gaps.current.delete(follower);
      follower.playbackRate = 1;
      fadeIn(lead, gen);
      fadeIn(follower, gen);
    };
    // When the follower last went back to rate 1 within the band.
    let settling: number | null = null;
    const tick = () => {
      if (generation.current !== gen) return;
      if (performance.now() - began >= SYNC_GATE_LIMIT_MS) {
        if (
          !follower.paused &&
          !follower.error &&
          Math.abs(follower.currentTime - lead.currentTime) > SYNC_RESEEK_S
        )
          follower.currentTime = lead.currentTime;
        return release();
      }
      if (!lead.paused && !follower.paused && !follower.error) {
        const gap = follower.currentTime - lead.currentTime;
        if (Math.abs(gap) <= SYNC_NUDGE_FROM_S) {
          follower.playbackRate = 1;
          settling ??= performance.now();
          if (performance.now() - settling >= SYNC_GATE_SETTLE_MS)
            return release();
        } else if (Math.abs(gap) > SYNC_RESEEK_S && !reseeked) {
          settling = null;
          reseeked = true;
          follower.playbackRate = 1;
          follower.currentTime = lead.currentTime;
        } else {
          settling = null;
          follower.playbackRate =
            1 -
            Math.max(
              -SYNC_GATE_MAX_NUDGE,
              Math.min(SYNC_GATE_MAX_NUDGE, gap * SYNC_GATE_GAIN),
            );
        }
      }
      gate.current = window.setTimeout(tick, SYNC_GATE_TICK_MS);
    };
    gate.current = window.setTimeout(tick, 0);
  };

  useEffect(
    () => () => {
      if (gate.current !== null) window.clearTimeout(gate.current);
    },
    [],
  );

  const stop = (clear = true) => {
    generation.current += 1;
    preparation.current?.abort();
    setBusy(false);
    for (const element of Object.values(elements.current)) element?.pause();
    resetRates();
    resetAudible();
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
    if (tracks.length === 2 && tracks[0] === 'call') tracks.reverse();
    if (tracks.length === 0) return;
    const gen = ++generation.current;
    preparation.current?.abort();
    const operation = new AbortController();
    preparation.current = operation;
    const timeout = window.setTimeout(
      () =>
        operation.abort(
          new Error('Audio did not become ready. Try Play again.'),
        ),
      PREPARE_TIMEOUT_MS,
    );
    setPlaying(false);
    setBusy(true);
    setError('');
    try {
      for (const element of Object.values(elements.current)) element?.pause();
      const at = Math.max(0, atMs - part.offsetMs) / 1000;
      const selected = tracks.map((track) => ({
        track,
        element: elements.current[track]!,
      }));
      const sources = await abortable(
        Promise.all(selected.map(({ track }) => url(part.part, track))),
        operation.signal,
      );
      if (generation.current !== gen) return;
      // Cold tracks must all load metadata before seeking. Assigning a time
      // before metadata can be ignored by a webview; Promise.all(play) alone
      // also lets a ready track run while its sibling is still loading.
      await Promise.all(
        selected.map(async ({ element }, index) => {
          const src = sources[index];
          element.preload = 'auto';
          if (element.src !== src) element.src = src;
          await mediaReady(
            element,
            () => element.readyState >= 1,
            operation.signal,
          );
        }),
      );
      if (generation.current !== gen) return;
      await Promise.all(
        selected.map(async ({ element }) => {
          element.currentTime = at;
          await mediaReady(
            element,
            // HAVE_CURRENT_DATA: the frame at the new position is decoded.
            // A paused GStreamer-backed WebKit can stay there until play(),
            // so waiting for HAVE_FUTURE_DATA would never start.
            () => !element.seeking && element.readyState >= 2,
            operation.signal,
          );
        }),
      );
      if (generation.current !== gen) return;
      current.current = { part: part.part, tracks };
      resetRates();
      resetAudible();
      const [lead, follower] = selected.map(({ element }) => element);
      if (lead && follower) {
        for (const element of [lead, follower]) {
          element.volume = SILENT_VOLUME;
        }
        follower.preservesPitch = false;
      }
      setPositionMs(part.offsetMs + at * 1000);
      // Both start in the same task. A webview can play a track yet never
      // settle its play() promise (WebKitGTK at HAVE_CURRENT_DATA), so the
      // player counts as playing once both are asked. A refused Call
      // must not stop a working microphone.
      const started = Promise.all(
        selected.map(async ({ element, track }) => {
          try {
            await element.play();
          } catch (error) {
            if (!follower || track !== 'call') throw error;
            if (generation.current === gen)
              setError(failure(error, 'Call audio could not be played.'));
          }
        }),
      );
      if (lead && follower) holdUntilInStep(lead, follower, gen);
      window.clearTimeout(timeout);
      setPlaying(true);
      setBusy(false);
      await started;
    } catch (e) {
      if (generation.current === gen) {
        // A sibling may already have started before another play rejects.
        for (const element of Object.values(elements.current)) element?.pause();
        operation.abort();
        clearRange();
        setPlaying(false);
        setError(failure(e, 'This audio could not be played.'));
      }
    } finally {
      window.clearTimeout(timeout);
      if (generation.current === gen) setBusy(false);
    }
  };

  // The lead always plays at rate 1, so position, turn ends and part
  // advance are unaffected by the follower's nudge.
  const follow = (other: HTMLAudioElement, lead: HTMLAudioElement) => {
    const recent = gaps.current.get(other) ?? [];
    recent.push(other.currentTime - lead.currentTime);
    if (recent.length > SYNC_SMOOTHING) recent.shift();
    gaps.current.set(other, recent);
    const gap = recent.reduce((sum, value) => sum + value, 0) / recent.length;
    if (Math.abs(gap) > SYNC_RESEEK_S) {
      other.playbackRate = 1;
      other.currentTime = lead.currentTime;
      gaps.current.delete(other);
    } else if (
      Math.abs(gap) <= SYNC_NUDGE_UNTIL_S ||
      (Math.abs(gap) <= SYNC_NUDGE_FROM_S && other.playbackRate === 1)
    ) {
      if (other.playbackRate !== 1) other.playbackRate = 1;
    } else {
      const nudge = Math.max(
        -SYNC_MAX_NUDGE,
        Math.min(SYNC_MAX_NUDGE, gap * SYNC_GAIN),
      );
      other.playbackRate = 1 - nudge;
    }
  };

  // The first playing track leads: it moves the position, keeps the other
  // in step, stops at a bounded turn's end, and moves on to the next part at
  // part end during continuous playback.
  useEffect(() => {
    if (!playing) return;
    let lastCallTime = -1;
    let lastProgress = performance.now();
    const timer = window.setInterval(() => {
      const now = current.current;
      if (!now) return;
      const part = parts.find((candidate) => candidate.part === now.part);
      const [lead, ...rest] = now.tracks.map((t) => elements.current[t]!);
      if (!part || !lead) return;
      const posMs = part.offsetMs + lead.currentTime * 1000;
      const range = activeRange.current;
      if (range?.endMs != null && posMs >= range.endMs) {
        stop(true);
        setPositionMs(Math.min(range.endMs, totalMs));
        return;
      }
      setPositionMs(posMs);
      for (const other of rest) {
        if (other === elements.current.call) {
          if (other.currentTime !== lastCallTime) {
            lastCallTime = other.currentTime;
            lastProgress = performance.now();
          }
          if (
            other.error ||
            other.paused ||
            performance.now() - lastProgress >= 1000
          ) {
            setError(
              (message) => message || 'Call audio stopped. Try Play again.',
            );
            if (other.error || other.paused) continue;
          }
        }
        if (gate.current !== null) continue;
        follow(other, lead);
        // A corrective seek is not evidence that the decoder advanced.
        lastCallTime = other.currentTime;
      }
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
          stop(true);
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
