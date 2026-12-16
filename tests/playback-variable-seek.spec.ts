import { test, expect } from '@playwright/test';
import { standIn } from './fixtures/stand-in';
import { durationMs, points, syntheticTrack } from './fixtures/variable-audio';

type Peak = { hz: number; from: number; to: number };
type Heard = {
  start: number;
  duration: number;
  full: number;
  done: boolean;
  peaks: Peak[];
};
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
  browserName,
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
        full: -1,
        done: false,
        peaks: [],
        duration: this.duration,
      };
      probe.heard.push(data);
      const bin = new Float32Array(analyser.frequencyBinCount);
      const sample = () => {
        if (!probe.heard.includes(data) || this.paused) return;
        const now = performance.now();
        const elapsed = Math.round(now - began);
        if (!this.muted && this.volume === 1 && data.full < 0)
          data.full = elapsed;
        analyser.getFloatFrequencyData(bin);
        const peak = bin.indexOf(Math.max(...bin));
        const hz = (peak * context.sampleRate) / analyser.fftSize;
        // Keep the whole sequence. WebKit can briefly return the previous
        // tone after a seek, even with a bare media element.
        const audible =
          !this.muted && this.volume > 0.1 && bin[peak] > -45 && hz > 400;
        if (audible && !data.start) data.start = Math.round(now - probe.click);
        const tone = audible ? Math.round(hz / 62.5) * 62.5 : 0;
        const last = data.peaks.at(-1);
        if (last?.hz === tone) last.to = elapsed;
        else data.peaks.push({ hz: tone, from: elapsed, to: elapsed });
        if (elapsed < 1800) requestAnimationFrame(sample);
        else data.done = true;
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
  const previous = new Map<number, number>();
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
          window.seekProbe.heard.every((item) => item.done),
        expected.length,
        { timeout: 8000 },
      );
      const result = await page.evaluate(() => window.seekProbe.heard);
      await player
        .getByRole('button', { name: 'Pause', exact: true })
        .press('Enter');
      console.log(JSON.stringify({ choice, at, result }));
      for (const [slot, track] of expected.entries()) {
        const data = result[slot];
        const pilot = 500 + 2000 * track + 125 * i;
        const stable = data.peaks.filter((p) => p.to - p.from >= 30);
        const first = stable.find((p) => p.hz === pilot);
        const marker = stable.find(
          (p) => p.hz === pilot + 62.5 && p.from > (first?.to ?? Infinity),
        );
        expect(first, JSON.stringify(data)).toBeDefined();
        expect(marker, JSON.stringify(data)).toBeDefined();
        expect(marker!.from).toBeGreaterThanOrEqual(774);
        expect(marker!.from).toBeLessThanOrEqual(
          browserName === 'webkit' ? 1700 : 1274,
        );
        const old = previous.get(track);
        if (old && browserName === 'webkit') {
          for (const p of stable)
            if (p.hz === old || p.hz === old + 62.5)
              expect(p.to).toBeLessThanOrEqual(900);
        }
        previous.set(track, pilot);
        expect(data.full).toBeGreaterThanOrEqual(0);
        expect(data.full).toBeLessThanOrEqual(1700);
        // WebKit consistently subtracts 132 ms even on a one-minute file.
        expect(Math.abs(data.duration * 1000 - durationMs)).toBeLessThanOrEqual(
          200,
        );
      }
    }
  }
  expect(await page.evaluate(() => window.seekProbe.reads)).toEqual(tracks);
});
