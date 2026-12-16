import { test, expect } from '@playwright/test';
import { standIn } from './fixtures/stand-in';
import { durationMs, points, syntheticTrack } from './fixtures/variable-audio';

type Heard = { start: number; pilot: number; marker: number; duration: number };
declare global {
  interface Window {
    seekProbe: {
      context: AudioContext;
      heard: Heard[];
      reads: string[];
      click: number;
      reset: () => void;
    };
  }
}

test('an hour of variable-rate speech-like audio seeks to the heard marker on each track and Both', async ({
  page,
}) => {
  test.setTimeout(150_000);
  const title = 'Fictional greenhouse tone test';
  const tracks = ['microphone', 'call'];
  for (const [i, name] of tracks.entries()) {
    const body = syntheticTrack(i);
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
            transcript: [{ atMs: 0, text: 'Test tones only.', label: 'you' }],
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
  await page.evaluate(() => {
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
    const context = new AudioContext();
    const probe = (window.seekProbe = {
      context,
      heard: [] as Heard[],
      reads: [] as string[],
      click: 0,
      reset: () => {
        probe.heard = [];
      },
    });
    ipc.invoke = async (cmd, args, ...rest) => {
      if (cmd !== 'kept_meeting_audio') return invoke(cmd, args, ...rest);
      probe.reads.push(args.track);
      return (await fetch('/generated-' + args.track)).arrayBuffer();
    };
    document.addEventListener(
      'click',
      () => {
        probe.click = performance.now();
        void context.resume();
      },
      true,
    );
    const nodes = new WeakMap<HTMLMediaElement, AnalyserNode>();
    const play = HTMLMediaElement.prototype.play;
    HTMLMediaElement.prototype.play = function () {
      let analyser = nodes.get(this);
      if (!analyser) {
        analyser = context.createAnalyser();
        analyser.fftSize = 4096;
        analyser.smoothingTimeConstant = 0;
        const silence = context.createGain();
        silence.gain.value = 0;
        context
          .createMediaElementSource(this)
          .connect(analyser)
          .connect(silence)
          .connect(context.destination);
        nodes.set(this, analyser);
      }
      const data: Heard = {
        start: 0,
        pilot: 0,
        marker: 0,
        duration: this.duration,
      };
      probe.heard.push(data);
      const bin = new Float32Array(analyser.frequencyBinCount);
      const sample = () => {
        if (!probe.heard.includes(data) || this.paused) return;
        analyser.getFloatFrequencyData(bin);
        const peak = bin.indexOf(Math.max(...bin));
        const hz = (peak * context.sampleRate) / analyser.fftSize;
        // Identify the pilot and transition by frequency only. Do not
        // use the element time to decide where playback actually landed.
        if (bin[peak] > -45 && this.volume > 0.1 && hz > 400) {
          const rounded = Math.round(hz / 62.5);
          if (rounded % 2 === 0 && !data.pilot) {
            data.pilot = rounded * 62.5;
            data.start = performance.now() - probe.click;
          } else if (data.pilot && rounded * 62.5 === data.pilot + 62.5) {
            data.marker = performance.now() - began;
            return;
          }
        }
        requestAnimationFrame(sample);
      };
      let began = 0;
      this.addEventListener(
        'playing',
        () => {
          began = performance.now();
          requestAnimationFrame(sample);
        },
        { once: true },
      );
      return play.call(this);
    };
  });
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
  for (const choice of [...tracks, 'both']) {
    await player.getByRole('combobox').selectOption(choice);
    const expected = choice === 'both' ? [0, 1] : [tracks.indexOf(choice)];
    for (const [i, at] of points.entries()) {
      await player.getByRole('slider').fill(String(at * 1000));
      await page.evaluate(() => window.seekProbe.reset());
      await player
        .getByRole('button', { name: 'Play', exact: true })
        .press('Enter');
      await page.waitForFunction(
        (n) =>
          window.seekProbe.heard.length === n &&
          window.seekProbe.heard.every((item) => item.marker > 0),
        expected.length,
        { timeout: 8000 },
      );
      const result = await page.evaluate(() => window.seekProbe.heard);
      await player
        .getByRole('button', { name: 'Pause', exact: true })
        .press('Enter');
      console.log({ choice, at, result });
      expect(result.map((r) => r.pilot).sort((a, b) => a - b)).toEqual(
        expected.map((t) => 500 + 2000 * t + 125 * i),
      );
      for (const sample of result) {
        expect(Math.abs(sample.marker - 1024)).toBeLessThanOrEqual(250);
        expect(
          Math.abs(sample.duration * 1000 - durationMs),
        ).toBeLessThanOrEqual(64);
      }
    }
  }
  expect(await page.evaluate(() => window.seekProbe.reads)).toEqual(tracks);
});
