import { expect, test, type Page } from '@playwright/test';
import { standIn } from './fixtures/stand-in';

// A pausable stand-in for AudioContext. Each context has its own clock that
// moves only while it runs, so a test can stop the clock while the context
// still reports "running", as WebKit did on Linux after Pause then Play.
type FakeContext = {
  state: string;
  frozen: boolean;
  currentTime: number;
  starts: { when: number; first: number; duration: number }[];
};
declare global {
  interface Window {
    clocks: {
      all: FakeContext[];
      freezeResumed: boolean;
      freezeNew: boolean;
      holdSuspend: boolean;
    };
  }
}

async function open(page: Page) {
  await page.addInitScript(() => {
    const clocks: Window['clocks'] = (window.clocks = {
      all: [],
      freezeResumed: false,
      freezeNew: false,
      holdSuspend: false,
    });
    window.AudioContext = class extends EventTarget {
      state = 'suspended';
      sampleRate = 16000;
      destination = {};
      frozen = clocks.freezeNew;
      starts: FakeContext['starts'] = [];
      elapsed = 0;
      since = 0;
      constructor() {
        super();
        clocks.all.push(this);
      }
      get currentTime() {
        const running = this.state === 'running' && !this.frozen;
        return (
          this.elapsed + (running ? (performance.now() - this.since) / 1000 : 0)
        );
      }
      change(state: string) {
        this.elapsed = this.currentTime;
        this.since = performance.now();
        this.state = state;
        this.dispatchEvent(new Event('statechange'));
      }
      freeze() {
        this.elapsed = this.currentTime;
        this.frozen = true;
      }
      async suspend() {
        if (clocks.holdSuspend) await new Promise(() => {});
        this.change('suspended');
      }
      async resume() {
        if (this.state === 'closed') throw new Error('closed');
        if (this.state === 'running') return;
        if (this.elapsed && clocks.freezeResumed) this.frozen = true;
        this.change('running');
      }
      async close() {
        this.change('closed');
      }
      createGain() {
        return {
          connect() {},
          gain: {
            value: 1,
            setValueAtTime() {},
            linearRampToValueAtTime() {},
            cancelScheduledValues() {},
          },
        };
      }
      createBuffer(channels: number, length: number, rate: number) {
        return new AudioBuffer({
          numberOfChannels: channels,
          length,
          sampleRate: rate,
        });
      }
      async decodeAudioData() {
        const pcm = this.createBuffer(1, 16000 * 10, 16000);
        // Sample values count back from the end, so a piece's first
        // sample tells where in the recording it begins.
        const samples = pcm.getChannelData(0);
        for (let i = 0; i < samples.length; i++)
          samples[i] = i - samples.length;
        return pcm;
      }
      createBufferSource() {
        const starts = this.starts;
        return {
          onended: null,
          buffer: null as AudioBuffer | null,
          connect() {},
          disconnect() {},
          stop() {},
          start(when: number) {
            starts.push({
              when,
              first: this.buffer!.getChannelData(0)[0],
              duration: this.buffer!.duration,
            });
          },
        };
      }
    } as unknown as typeof AudioContext;
    const title = 'Fictional orchard planning';
    Object.assign(window, {
      standInMeetings: [
        {
          title,
          startedAtMs: 1,
          durationMs: 5000,
          sources: 'both',
          transcript: [
            { atMs: 500, label: 'you', text: 'Fictional opening turn.' },
            { atMs: 2500, label: 'them', text: 'Fictional second turn.' },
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
            tracks: [
              { track: 'microphone', durationMs: 5000 },
              { track: 'call', durationMs: 5000 },
            ],
          },
        ],
      },
      alerts: [] as string[],
    });
  });
  await standIn(page);
  await page
    .getByRole('button', { name: 'Meetings', exact: true })
    .press('Enter');
  await page
    .getByRole('list', { name: 'Meetings' })
    .getByRole('button', { name: /^Fictional orchard planning/ })
    .press('Enter');
  const player = page.getByRole('region', { name: 'Audio', exact: true });
  await expect(player).toBeVisible();
  // Keep every alert, including one that is shown only briefly.
  await player.evaluate((region) => {
    const { alerts } = window as unknown as { alerts: string[] };
    new MutationObserver(() => {
      const text = region.querySelector('[role=alert]')?.textContent;
      if (text) alerts.push(text);
    }).observe(region, { childList: true, subtree: true, characterData: true });
  });
  return player;
}
const alerts = (page: Page) =>
  page.evaluate(() => (window as unknown as { alerts: string[] }).alerts);
const clocks = (page: Page) =>
  page.evaluate(() =>
    window.clocks.all.map(({ state, starts }) => ({ state, starts })),
  );

/** Plays a turn, pauses, and waits until the player has suspended its clock. */
async function playThenPause(page: Page) {
  const player = await open(page);
  const turn = page.locator('.transcript-segment').first();
  await turn.getByRole('button', { name: /^Play 0:00/ }).press('Enter');
  await expect(player.getByRole('slider')).toHaveAttribute(
    'aria-valuetext',
    /^0:01/,
  );
  await turn.getByRole('button', { name: /^Pause 0:00/ }).press('Enter');
  await expect
    .poll(async () => (await clocks(page)).map((c) => c.state))
    .toEqual(['suspended']);
  return { player, turn };
}

test('Play after Pause moves to a fresh clock when the old one never restarts', async ({
  page,
}) => {
  const { player, turn } = await playThenPause(page);
  await page.evaluate(() => (window.clocks.freezeResumed = true));
  await turn.getByRole('button', { name: /^Play 0:00/ }).press('Enter');
  await expect
    .poll(async () => (await clocks(page)).map((c) => c.state))
    .toEqual(['closed', 'running']);
  // The same whole turn plays, on both tracks, from its beginning.
  const [old, fresh] = await clocks(page);
  expect(old.starts).toHaveLength(4);
  await expect.poll(async () => (await clocks(page))[1].starts.length).toBe(2);
  const replay = (await clocks(page))[1].starts;
  expect(replay[0].when).toBe(replay[1].when);
  expect(replay.map(({ first, duration }) => ({ first, duration }))).toEqual(
    old.starts.slice(2).map(({ first, duration }) => ({ first, duration })),
  );
  expect(fresh.state).toBe('running');
  await expect(turn).toHaveClass(/is-playing/);
  await expect(player.getByRole('slider')).toHaveAttribute(
    'aria-valuetext',
    /^0:01/,
  );
  expect(await alerts(page)).toEqual([]);
});

test('a fresh clock that does not start either is reported, not retried', async ({
  page,
}) => {
  const { player, turn } = await playThenPause(page);
  await page.evaluate(() => {
    window.clocks.freezeResumed = true;
    window.clocks.freezeNew = true;
  });
  await turn.getByRole('button', { name: /^Play 0:00/ }).press('Enter');
  await expect(player.getByRole('alert')).toContainText(
    'Audio was interrupted',
    { timeout: 10_000 },
  );
  expect((await clocks(page)).map((c) => c.state)).toEqual([
    'closed',
    'closed',
  ]);
  await expect(
    player.getByRole('button', { name: 'Play', exact: true }),
  ).toBeVisible();
});

test('audio that restarted and then stopped is still an interruption', async ({
  page,
}) => {
  const { player, turn } = await playThenPause(page);
  await turn.getByRole('button', { name: /^Play 0:00/ }).press('Enter');
  await expect(player.getByRole('slider')).toHaveAttribute(
    'aria-valuetext',
    /^0:01/,
  );
  await page.evaluate(() =>
    (window.clocks.all[0] as unknown as { freeze: () => void }).freeze(),
  );
  await expect(player.getByRole('alert')).toContainText(
    'Audio was interrupted',
  );
  expect((await clocks(page)).map((c) => c.state)).toEqual(['closed']);
});

test('Pause while a restarted clock is stuck stays paused', async ({
  page,
}) => {
  const { player, turn } = await playThenPause(page);
  await page.evaluate(() => (window.clocks.freezeResumed = true));
  await turn.getByRole('button', { name: /^Play 0:00/ }).press('Enter');
  await expect.poll(async () => (await clocks(page))[0].starts.length).toBe(4);
  await turn.getByRole('button', { name: /^Pause 0:00/ }).press('Enter');
  await page.waitForTimeout(3000);
  expect(await clocks(page)).toHaveLength(1);
  expect(await alerts(page)).toEqual([]);
  await expect(
    player.getByRole('button', { name: 'Play', exact: true }),
  ).toBeVisible();
});

test('a suspend that never finishes does not hide later stuck clocks', async ({
  page,
}) => {
  test.setTimeout(60_000);
  const player = await open(page);
  const play = player.getByRole('button', { name: 'Play', exact: true });
  await play.press('Enter');
  await expect(player.getByRole('slider')).toHaveAttribute(
    'aria-valuetext',
    /^0:01/,
  );
  await page.evaluate(() => {
    window.clocks.holdSuspend = true;
    window.clocks.freezeNew = true;
  });
  await player
    .getByRole('button', { name: 'Pause', exact: true })
    .press('Enter');
  // Let the player ask for the suspension after its fade.
  await page.waitForTimeout(250);
  await play.press('Enter');
  await expect(player.getByRole('alert')).toContainText(
    'Audio took too long to load',
    { timeout: 20_000 },
  );
  // This Play opens its own clock. If that sticks, say so.
  await play.press('Enter');
  await expect(player.getByRole('alert')).toContainText(
    'Audio was interrupted',
    { timeout: 10_000 },
  );
  expect((await clocks(page)).map((c) => c.state)).toEqual([
    'closed',
    'closed',
  ]);
});
