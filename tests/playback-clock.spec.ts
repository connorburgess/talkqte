import { frameIndex } from '../src/lib/indexAac';
import { test, expect } from '@playwright/test';
import { standIn } from './fixtures/stand-in';
import { durationMs, points, syntheticTrack } from './fixtures/variable-audio';

type StopTiming = {
  requestedSeconds: number | null;
  scheduledAtFrame: number;
  cut: number;
};
type OffendingBlock = {
  serial: number;
  frame: number;
  rawFrame: number;
  serialDelta: number | null;
  frameDelta: number | null;
  peak: number;
  stop?: StopTiming;
  originAtDelivery: number;
};

// The player left one clock for a new one.
type ClockMove = {
  play: number;
  states: AudioContextState[];
  scheduledAtFrame?: number;
  abandoned?: ClockProbe['beforeClose'];
};

type ClockProbe = {
  ctx: AudioContext;
  audio: Float32Array;
  scheduled: Float32Array[];
  states: AudioContextState[];
  beforeClose?: {
    state: AudioContextState;
    frame: number;
    msSinceAction: number;
  };
  origin: number;
  received: number;
  action: number;
  latency: number;
  active: number;
  peak: number;
  decoded: number[];
  armed: boolean;
  cut: number;
  stale: number;
  stop?: StopTiming;
  replacementScheduledAt?: number;
  plays: number;
  moves: ClockMove[];
  offenders?: {
    count: number;
    first: OffendingBlock;
    peak: OffendingBlock;
    last: OffendingBlock;
  };
};
declare global {
  interface Window {
    clockTest: ClockProbe;
  }
}

// Each case measures real-time worklet output while decoding two tracks.
// Keep the clock probes off one another's render deadlines on the same
// runner. Default mode still runs later cases independently after a failure.
test.describe.configure({ mode: 'default' });

for (const rate of [44100, 48000, 24000, 16000, 0])
  test(
    rate === 0
      ? 'a damaged Call still plays Microphone'
      : 'one clock plays an hour of synthetic AAC in bounded pieces at ' +
          rate +
          ' Hz',
    async ({ page }, testInfo) => {
      // Moving is right only when a clock resumed from suspension never
      // advanced. Leaving a healthy clock, or a second one, is a fault.
      let checkedMoves = 0;
      const checkMoves = async () => {
        const moves = await page.evaluate(() => window.clockTest.moves);
        for (const move of moves.slice(checkedMoves))
          testInfo.annotations.push({
            type: 'playback moved to a fresh clock',
            description: JSON.stringify(move),
          });
        checkedMoves = moves.length;
        expect(new Set(moves.map((move) => move.play)).size).toBe(moves.length);
        for (const { states, scheduledAtFrame, abandoned } of moves) {
          expect(states[0]).toBe('suspended');
          expect(abandoned?.state).toBe('running');
          expect(abandoned?.frame).toBe(scheduledAtFrame);
        }
      };
      const damaged = rate === 0;
      page.on('console', (msg) => {
        if (
          msg.type() === 'warning' ||
          msg.type() === 'error' ||
          msg.text().startsWith('First piece')
        )
          console.log(msg.text());
      });
      test.setTimeout(210_000);
      const title = 'Fictional greenhouse tone test';
      const tracks = ['microphone', 'call'];
      for (const [i, name] of tracks.entries()) {
        const body =
          damaged && i === 1 ? Buffer.from([0, 0, 0]) : syntheticTrack(i);
        if (!damaged) {
          const { offsets } = frameIndex(Uint8Array.from(body).buffer);
          await page.route('**/reference-' + i, (route) =>
            route.fulfill({ body: body.subarray(offsets[990], offsets[1990]) }),
          );
        }
        await page.route('**/generated-' + name, (route) =>
          route.fulfill({ body, contentType: 'application/octet-stream' }),
        );
      }
      await page.addInitScript(
        ({ title, tracks, durationMs }) => {
          Object.assign(window, {
            standInMeetings: [
              {
                title,
                startedAtMs: 1,
                durationMs,
                sources: 'both',
                transcript: [
                  { atMs: 0, text: 'Test tones only.', label: 'you' },
                ],
                notes: '',
                cues: [],
              },
            ],
            standInAudio: {
              [title]: [
                {
                  part: 0,
                  offsetMs: 0,
                  tracks: tracks.map((track) => ({ track, durationMs })),
                },
              ],
            },
          });
        },
        { title, tracks, durationMs },
      );
      await standIn(page);
      await page.evaluate(async (rate) => {
        const ipc = (
          window as unknown as {
            __TAURI_INTERNALS__: {
              invoke: (
                cmd: string,
                args: Record<string, string>,
                ...rest: unknown[]
              ) => Promise<unknown>;
            };
          }
        ).__TAURI_INTERNALS__;
        const invoke = ipc.invoke.bind(ipc);
        ipc.invoke = async (cmd, args, ...rest) => {
          if (cmd !== 'kept_meeting_audio') return invoke(cmd, args, ...rest);
          return (await fetch('/generated-' + args.track)).arrayBuffer();
        };
        const RealContext = AudioContext;
        const make = () => {
          const ctx = new RealContext({ sampleRate: rate || 48000 });
          if (rate && ctx.sampleRate !== rate)
            throw new Error('Requested sample rate unavailable');
          return ctx;
        };
        const first = make();
        const audio = new Float32Array(first.sampleRate * 65);
        const probe = (window.clockTest = {
          ctx: first,
          audio,
          scheduled: [],
          states: [],
          origin: -1,
          received: -1,
          action: 0,
          latency: 0,
          active: 0,
          peak: 0,
          decoded: [] as number[],
          armed: false,
          cut: Infinity,
          stale: 0,
          plays: 0,
          moves: [],
        } as ClockProbe);
        // A press once never returned and left no sign of where it stopped.
        // The failure trace keeps these; the last one names the step.
        const mark = (step: string) =>
          console.debug('Audio step', step, Math.round(performance.now()));
        const instrument = async (ctx: AudioContext) => {
          for (const name of ['resume', 'suspend'] as const) {
            const call = ctx[name].bind(ctx);
            ctx[name] = () => {
              mark(name + ' called');
              const done = call();
              mark(name + ' returned');
              void done.then(
                () => mark(name + ' settled'),
                () => mark(name + ' refused'),
              );
              return done;
            };
          }
          ctx.addEventListener('statechange', () => {
            if (probe.ctx === ctx && probe.states.length < 8)
              probe.states.push(ctx.state);
          });
          // The player closes an interrupted clock before showing the alert.
          // Capture whether it was suspended or still reported running.
          const close = ctx.close.bind(ctx);
          ctx.close = () => {
            probe.beforeClose ??= {
              state: ctx.state,
              frame: Math.round(ctx.currentTime * ctx.sampleRate),
              msSinceAction: Math.round(performance.now() - probe.action),
            };
            return close();
          };
          const tapURL = URL.createObjectURL(
            new Blob(
              [
                `
      class PCM extends AudioWorkletProcessor {
        serial=0;
        process(inputs){
          this.serial++;
          const block=inputs[0][0];
          if(block)this.port.postMessage([currentFrame,block,this.serial]);
          return true;
        }
      }
      registerProcessor('pcm',PCM);
    `,
              ],
              { type: 'text/javascript' },
            ),
          );
          await ctx.audioWorklet.addModule(tapURL);
          const tap = new AudioWorkletNode(ctx, 'pcm');
          tap.connect(ctx.destination); // processor emits silence
          let previousSerial: number | undefined,
            previousRawFrame: number | undefined,
            previousEffectiveFrame: number | undefined;
          tap.port.onmessage = ({ data: [frame, samples, serial] }) => {
            if (probe.ctx !== ctx) return;
            const serialDelta =
              previousSerial === undefined ? null : serial - previousSerial;
            // Chromium's AudioWorkletGlobalScope.currentFrame can repeat a
            // callback burst's starting frame across consecutive 128-frame
            // render quanta. Reconstruct the monotonic quantum frame so new
            // replacement audio starting at probe.origin is not misclassified as
            // stale audio from before the seek.
            const effectiveFrame =
              previousEffectiveFrame === undefined || serialDelta === null
                ? frame
                : Math.max(
                    frame,
                    previousEffectiveFrame + serialDelta * samples.length,
                  );
            // Allow the 5 ms fade and one extra Chromium quantum in flight.
            if (
              effectiveFrame >= probe.cut &&
              (probe.origin < 0 ||
                effectiveFrame + samples.length <= probe.origin)
            ) {
              let peak = 0;
              for (const v of samples) peak = Math.max(peak, Math.abs(v));
              probe.stale = Math.max(probe.stale, peak);
              if (peak >= 0.05) {
                // Deltas refer to the preceding delivered block, even if silent.
                const block = {
                  serial,
                  frame: effectiveFrame,
                  rawFrame: frame,
                  peak,
                  serialDelta,
                  frameDelta:
                    previousRawFrame === undefined
                      ? null
                      : frame - previousRawFrame,
                  stop: probe.stop,
                  originAtDelivery: probe.origin,
                };
                const summary = probe.offenders;
                if (!summary)
                  probe.offenders = {
                    count: 1,
                    first: block,
                    peak: block,
                    last: block,
                  };
                else {
                  summary.count++;
                  summary.last = block;
                  if (peak > summary.peak.peak) summary.peak = block;
                }
              }
            }
            previousSerial = serial;
            previousRawFrame = frame;
            previousEffectiveFrame = effectiveFrame;
            if (probe.origin < 0) return;
            // Chromium may repeat or skip currentFrame at a seam. Use the
            // reconstructed quantum frame to align the first delivered block.
            const pos =
              probe.received < 0
                ? effectiveFrame - probe.origin
                : probe.received;
            if (
              pos + samples.length <= 0 ||
              pos + samples.length > audio.length
            )
              return;
            if (
              !probe.latency &&
              samples.some((v: number) => Math.abs(v) > 0.05)
            )
              probe.latency = performance.now() - probe.action;
            audio.set(samples.subarray(Math.max(0, -pos)), Math.max(0, pos));
            probe.received = pos + samples.length;
          };
          const decode = ctx.decodeAudioData.bind(ctx);
          ctx.decodeAudioData = async (data) => {
            const inputBytes = data.byteLength;
            const pcm = await decode(data).catch((e) => {
              console.error(
                'ADTS decode failed',
                inputBytes,
                e.name,
                e.message,
              );
              throw e;
            });
            if (!probe.decoded.length)
              console.log(
                'First piece, decoded duration vs 145 frames',
                pcm.duration,
                145 * 0.064,
              );
            probe.decoded.push(pcm.duration);
            return pcm;
          };
          const makeGain = ctx.createGain.bind(ctx);
          ctx.createGain = () => {
            const gain = makeGain();
            const connect = gain.connect.bind(gain);
            gain.connect = ((dest: AudioNode) =>
              connect(
                dest === ctx.destination ? tap : dest,
              )) as typeof gain.connect;
            return gain;
          };
          const create = ctx.createBufferSource.bind(ctx);
          ctx.createBufferSource = () => {
            const node = create();
            const start = node.start.bind(node),
              stop = node.stop.bind(node);
            let bytes = 0;
            const release = () => {
              probe.active -= bytes;
              bytes = 0;
            };
            node.addEventListener('ended', release);
            node.stop = (when) => {
              // Measure after the scheduled fade and one queued Chromium block.
              // The clock may already be past the fade's end when the player
              // gets to stop: the output renders in bursts of several blocks,
              // and a busy page takes longer between reading the clock and
              // stopping. What was rendered before this call is not stale.
              const called = Math.round(ctx.currentTime * ctx.sampleRate);
              probe.cut =
                Math.max(
                  Math.ceil((when ?? ctx.currentTime) * ctx.sampleRate),
                  called,
                ) + 128;
              probe.stop = {
                requestedSeconds: when ?? null,
                scheduledAtFrame: called,
                cut: probe.cut,
              };
              release();
              stop(when);
            };
            node.start = (when = 0, offset, duration) => {
              if (probe.armed) {
                probe.origin = Math.round(when * ctx.sampleRate);
                probe.replacementScheduledAt = Math.round(
                  ctx.currentTime * ctx.sampleRate,
                );
                probe.armed = false;
              }
              bytes = node.buffer!.length * node.buffer!.numberOfChannels * 4;
              probe.active += bytes;
              probe.peak = Math.max(probe.peak, probe.active);
              start(when, offset, duration);
              // Only the first piece of each synthetic mono source covers the
              // pilot windows. Copy after scheduling both voices, off the render thread.
              if (Math.round(when * ctx.sampleRate) === probe.origin) {
                const scheduled = probe.scheduled;
                const buffer = node.buffer!;
                queueMicrotask(() => {
                  const prefix = new Float32Array(
                    Math.ceil(0.8 * ctx.sampleRate),
                  );
                  buffer.copyFromChannel(prefix, 0);
                  scheduled.push(prefix);
                });
              }
            };
            return node;
          };
          return ctx;
        };
        const arm = () => {
          probe.scheduled = [];
          probe.states = [probe.ctx.state];
          probe.cut = Infinity;
          probe.stale = 0;
          probe.offenders = undefined;
          probe.stop = undefined;
          probe.replacementScheduledAt = undefined;
          audio.fill(0, 0, Math.ceil(1.5 * probe.ctx.sampleRate));
          probe.action = performance.now();
          probe.armed = true;
          probe.latency = 0;
          probe.origin = -1;
          probe.received = -1;
        };
        document.addEventListener(
          'input',
          (e) => {
            if ((e.target as HTMLInputElement).type === 'range') arm();
          },
          true,
        );
        document.addEventListener(
          'click',
          (e) => {
            if (
              (e.target as HTMLElement)
                .closest('button')
                ?.textContent?.trim() === 'Play'
            ) {
              mark('Play pressed');
              probe.plays++;
              arm();
              mark('Play handed to the player');
            }
          },
          true,
        );
        // The player leaves a suspended clock that never restarts and plays
        // on a new one. Keep the next context measured and ready, and hold
        // its output to the same assertions.
        await instrument(first);
        let spare = await instrument(make());
        let used = false;
        window.AudioContext = class {
          constructor() {
            if (!used) {
              used = true;
              return first;
            }
            const move = {
              play: probe.plays,
              states: probe.states,
              scheduledAtFrame: probe.replacementScheduledAt,
              abandoned: probe.beforeClose,
            };
            probe.moves.push(move);
            console.warn(
              'Playback moved to a fresh clock',
              JSON.stringify(move),
            );
            const { action } = probe;
            probe.ctx = spare;
            probe.beforeClose = undefined;
            arm();
            probe.action = action;
            void instrument(make()).then((next) => (spare = next));
            return probe.ctx;
          }
        } as unknown as typeof AudioContext;
      }, rate);
      await page
        .getByRole('button', { name: 'Meetings', exact: true })
        .press('Enter');
      await page
        .getByRole('list', { name: 'Meetings' })
        .getByRole('button', { name: new RegExp('^' + title) })
        .press('Enter');
      await expect(
        page.getByRole('button', { name: 'Back to meetings', exact: true }),
      ).toBeFocused();
      const player = page.getByRole('region', { name: 'Audio', exact: true });
      if (damaged) {
        await player.getByRole('slider').fill('64000');
        await player
          .getByRole('button', { name: 'Play', exact: true })
          .press('Enter');
        await expect(player.getByRole('alert')).toContainText(
          'Call audio could not be decoded',
        );
        await page.waitForFunction(() => window.clockTest.latency > 0);
        await checkMoves();
        return;
      }
      for (const choice of rate < 44100 ? ['both'] : [...tracks, 'both']) {
        await player.getByRole('combobox').selectOption(choice);
        for (const [i, at] of points.entries()) {
          if (rate < 44100 && i > 0) break;
          await player.getByRole('slider').fill(String(at * 1000));
          if (!i)
            await player
              .getByRole('button', { name: 'Play', exact: true })
              .press('Enter');
          const long = choice === 'both' && !i;
          await page.waitForFunction(
            (seconds) => {
              const p = window.clockTest;
              return (
                p.received > seconds * p.ctx.sampleRate ||
                !!document.querySelector('.meeting-audio [role=alert]')
              );
            },
            long ? 60.5 : 1.3,
            { timeout: long ? 76000 : 12000 },
          );
          await checkMoves();
          if (await player.getByRole('alert').count()) {
            const alertDiag = await page.evaluate(() => {
              const p = window.clockTest;
              return {
                alert:
                  document
                    .querySelector('.meeting-audio [role=alert]')
                    ?.textContent?.trim() ?? null,
                state: p.ctx.state,
                states: p.states,
                beforeClose: p.beforeClose,
                scheduledAtFrame: p.replacementScheduledAt,
                currentTime: p.ctx.currentTime,
                origin: p.origin,
                received: p.received,
                decoded: p.decoded.length,
              };
            });
            console.log(JSON.stringify({ choice, at, rate, alertDiag }));
          }
          await expect(player.getByRole('alert')).toHaveCount(0);
          const result = await page.evaluate(
            async ({ choice, i, long, at, previousTargetSeconds }) => {
              const { audio, ctx, latency, peak, decoded } = window.clockTest;
              const rate = ctx.sampleRate;
              // A test-only continuous decode of 64 s, independent of the
              // player and its bounded queue. Each pilot has its own onset.
              const refs = long
                ? await Promise.all(
                    [0, 1].map(async (t) => {
                      const bytes = await (
                        await fetch('/reference-' + t)
                      ).arrayBuffer();
                      const pcm = await Object.getPrototypeOf(
                        ctx,
                      ).decodeAudioData.call(ctx, bytes);
                      return pcm
                        .getChannelData(0)
                        .subarray(pcm.length - Math.round(63.36 * rate));
                    }),
                  )
                : [];
              let samples = audio;
              const bin = (ms: number, hz: number, signal = samples) => {
                const start = Math.round((ms * rate) / 1000),
                  n = Math.round(0.016 * rate);
                let x = 0,
                  y = 0;
                for (let j = 0; j < n; j++) {
                  const phase = (2 * Math.PI * j * hz) / rate;
                  x += signal[start + j] * Math.cos(phase);
                  y += signal[start + j] * Math.sin(phase);
                }
                return (2 * Math.hypot(x, y)) / n;
              };
              const tracks = (
                choice === 'both' ? [0, 1] : [Number(choice === 'call')]
              ).map((t) => {
                const pilot = 500 + 2000 * t + 125 * i;
                let weakest = Infinity,
                  old = 0,
                  oldAt = 0;
                for (let ms = 16; ms < 800; ms += 16) {
                  weakest = Math.min(weakest, bin(ms, pilot));
                  if (i) {
                    const previous = Math.max(
                      bin(ms, pilot - 125),
                      bin(ms, pilot - 62.5),
                    );
                    if (previous > old) oldAt = ms;
                    old = Math.max(old, previous);
                  }
                }
                const measure = () =>
                  (long ? [1024, 10048, 60032] : [1024]).map((target, k) => {
                    const a = pilot + (k % 2) * 62.5,
                      b = pilot + ((k + 1) % 2) * 62.5;
                    for (let ms = target - 150; ms <= target + 150; ms++) {
                      const next = bin(ms - 8, b);
                      if (next > 0.15 && next > bin(ms - 8, a))
                        return ms - target;
                    }
                    return 999;
                  });
                const times = measure();
                // ffmpeg -f aac -i pipe:0 -f f32le pipe:1, then measure() with 6 preroll frames removed.
                // Independently measured from these AAC frames with FFmpeg
                // at 16 kHz. The transition spans the AAC overlap window.
                const expected =
                  t === 0
                    ? [20, 21, 21, 21, 21, 22, 26, 26]
                    : [29, 29, 29, 29, 30, 30, 30, 30];
                const absolute = times.map(
                  (value, k) =>
                    value -
                    (Math.round((at * 1000) / 64) * 64 - at * 1000) -
                    (k === 0
                      ? expected[i]
                      : t === 0
                        ? [0, 21, 20][k]
                        : [0, 30, 29][k]),
                );
                if (long) {
                  samples = refs[t];
                  const reference = measure();
                  samples = audio;
                  return {
                    weakest,
                    absolute,
                    old,
                    times: times.map((v, k) =>
                      v === 999 || reference[k] === 999
                        ? 999
                        : v - reference[k],
                    ),
                  };
                }
                // A gap can also put energy in the previous pilot's band.
                // Compare that same window before and after rendering. Keep
                // the assertion on the actual worklet output below.
                if (old >= 0.05) {
                  const first = Math.round((oldAt * rate) / 1000);
                  let silentFrames = 0,
                    longestSilence = 0;
                  for (
                    let j = first;
                    j < first + Math.round(0.016 * rate);
                    j++
                  ) {
                    silentFrames = audio[j] === 0 ? silentFrames + 1 : 0;
                    longestSilence = Math.max(longestSilence, silentFrames);
                  }
                  const levels = (signal: Float32Array) => ({
                    pilot: bin(oldAt, pilot, signal),
                    previous: bin(oldAt, pilot - 125, signal),
                    previousHigh: bin(oldAt, pilot - 62.5, signal),
                  });
                  const { scheduled, states, origin, replacementScheduledAt } =
                    window.clockTest;
                  return {
                    weakest,
                    old,
                    times,
                    absolute,
                    pilotFailure: {
                      oldAt,
                      pilot,
                      longestSilence,
                      origin,
                      replacementScheduledAt,
                      states,
                      sources: scheduled.map(levels),
                      rendered: levels(audio),
                    },
                  };
                }
                return { weakest, old, times, absolute };
              });
              const joins = [];
              if (long) {
                // Compare every sample across the boundary with uninterrupted PCM.
                for (let k = 1; k <= 7; k++) {
                  const index = Math.round(k * 8.32 * rate);
                  let max = 0;
                  for (let j = index - 512; j < index + 512; j++)
                    max = Math.max(
                      max,
                      Math.abs(audio[j] - (refs[0][j] + refs[1][j])),
                    );
                  joins.push(max);
                }
              }
              return {
                rate,
                latency,
                stale: window.clockTest.stale,
                ...(window.clockTest.offenders && {
                  seekFailure: {
                    rate,
                    previousTargetSeconds,
                    toSeconds: at,
                    replacementScheduledAt:
                      window.clockTest.replacementScheduledAt,
                    replacementOrigin: window.clockTest.origin,
                    ...window.clockTest.offenders,
                  },
                }),
                peak,
                tracks,
                joins,
                lengths: [...new Set(decoded)],
              };
            },
            {
              choice,
              i,
              long,
              at,
              previousTargetSeconds: points[i - 1] ?? null,
            },
          );
          console.log(JSON.stringify({ choice, at, result }));
          expect(result.stale).toBeLessThan(0.05);
          expect(result.latency).toBeGreaterThan(0);
          expect(result.peak).toBeLessThan(16 * 1024 * 1024);
          expect(Math.max(...result.lengths)).toBeLessThan(10);
          for (const track of result.tracks) {
            expect(track.weakest).toBeGreaterThan(0.15);
            expect(track.old).toBeLessThan(0.05);
            for (const error of track.absolute)
              expect(Math.abs(error)).toBeLessThanOrEqual(10);
          }
          if (long) {
            for (const [k, delta] of result.tracks[0].times.entries())
              expect(
                Math.abs(delta - result.tracks[1].times[k]),
              ).toBeLessThanOrEqual(5);
            for (const discontinuity of result.joins)
              expect(discontinuity).toBeLessThan(0.05);
          }
        }
        if (choice === 'both') {
          await player.getByRole('slider').fill('3597000');
          await expect(
            player.getByRole('button', { name: 'Play', exact: true }),
          ).toBeVisible({ timeout: 8000 });
          await expect(player.getByRole('alert')).toHaveCount(0);
          await expect(player.getByRole('slider')).toHaveValue('3600000');
          expect(
            await page.evaluate(
              () => window.clockTest.received / window.clockTest.ctx.sampleRate,
            ),
          ).toBeGreaterThan(2.95);
          await checkMoves();
        } else {
          await player
            .getByRole('button', { name: 'Pause', exact: true })
            .press('Enter');
          // Start the next track from a settled Pause. The button changes
          // before the fade and asynchronous clock suspension finish.
          // playback-start-sync covers Play during a pending suspension.
          await expect
            .poll(() => page.evaluate(() => window.clockTest.ctx.state))
            .toBe('suspended');
        }
      }
    },
  );
