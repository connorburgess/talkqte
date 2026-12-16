import { expect, test, type Page } from '@playwright/test';
import { standIn } from './fixtures/stand-in';

async function openPlayer(page: Page) {
  await page.addInitScript(() => {
    const w = window as any;
    w.standInMeetings = [
      {
        title: 'Fictional playback timing',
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
    ];
    w.standInAudio = {
      'Fictional playback timing': [
        {
          part: 0,
          offsetMs: 0,
          tracks: [
            { track: 'microphone', durationMs: 5000 },
            { track: 'call', durationMs: 5000 },
          ],
        },
      ],
    };
    w.standInAutoPriorContext = false;
    const probe = (window.transport = {
      starts: [] as number[],
      decodes: 0,
      hold: true,
      release: () => {},
      context: null as AudioContext | null,
    });
    const real = AudioContext.prototype.decodeAudioData;
    AudioContext.prototype.decodeAudioData = async function (bytes) {
      probe.context = this;
      const n = ++probe.decodes;
      if (n === 2 && probe.hold)
        await new Promise<void>((resolve) => {
          probe.release = resolve;
        });
      return real.call(this, bytes);
    };
    const start = AudioBufferSourceNode.prototype.start;
    AudioBufferSourceNode.prototype.start = function (
      when = 0,
      offset,
      duration,
    ) {
      probe.starts.push(when);
      start.call(this, when, offset, duration);
    };
  });
  await standIn(page);
  await page
    .getByRole('button', { name: 'Meetings', exact: true })
    .press('Enter');
  await page
    .getByRole('list', { name: 'Meetings' })
    .getByRole('button', { name: /^Fictional playback timing/ })
    .press('Enter');
  await expect(
    page.getByRole('button', { name: 'Back to meetings', exact: true }),
  ).toBeFocused();
  return page.getByRole('region', { name: 'Audio', exact: true });
}
declare global {
  interface Window {
    transport: {
      starts: number[];
      decodes: number;
      hold: boolean;
      release: () => void;
      context: AudioContext | null;
    };
  }
}
const starts = (page: Page) => page.evaluate(() => window.transport.starts);
async function delayed(page: Page) {
  const player = await openPlayer(page);
  await player
    .getByRole('button', { name: 'Play', exact: true })
    .press('Enter');
  await page.waitForFunction(() => window.transport.decodes === 2);
  await expect(
    player.getByRole('button', { name: 'Cancel playback' }),
  ).toBeVisible();
  expect(await starts(page)).toEqual([]);
  return player;
}
for (const width of [390, 1320]) {
  test(
    width + 'px: cold and warm starts schedule both tracks together',
    async ({ page }) => {
      await page.setViewportSize({ width, height: 844 });
      const player = await delayed(page);
      await page.evaluate(() => window.transport.release());
      await expect.poll(() => starts(page)).toHaveLength(2);
      await player
        .getByRole('button', { name: 'Pause', exact: true })
        .press('Enter');
      await player
        .getByRole('button', { name: 'Play', exact: true })
        .press('Enter');
      await expect.poll(() => starts(page)).toHaveLength(4);
      const [a, b, c, d] = await starts(page);
      expect(a).toBe(b);
      expect(c).toBe(d);
    },
  );
}
for (const action of ['Cancel', 'Track', 'Seek', 'Leave', 'Turn']) {
  test(action + ' during decode prevents a stale start', async ({ page }) => {
    const player = await delayed(page);
    if (action === 'Cancel')
      await player
        .getByRole('button', { name: 'Cancel playback' })
        .press('Enter');
    if (action === 'Track')
      await player.getByRole('combobox').selectOption('call');
    if (action === 'Seek') await player.getByRole('slider').fill('2000');
    if (action === 'Leave')
      await page
        .getByRole('button', { name: 'Back to meetings', exact: true })
        .press('Enter');
    if (action === 'Turn')
      await page
        .getByRole('button', { name: /^Play 0:00/ })
        .first()
        .press('Enter');
    await page.evaluate(() => window.transport.release());
    if (action === 'Cancel')
      await player
        .getByRole('button', { name: 'Play', exact: true })
        .press('Enter');
    const count = action === 'Leave' ? 0 : action === 'Track' ? 1 : 2;
    await expect.poll(() => starts(page)).toHaveLength(count);
    await page.waitForTimeout(250);
    expect(await starts(page)).toHaveLength(count);
    if (action === 'Turn') {
      await expect(page.locator('.transcript-segment.is-playing')).toHaveCount(
        1,
      );
      await expect(
        player.getByRole('button', { name: 'Play', exact: true }),
      ).toBeVisible();
      await expect(page.locator('.transcript-segment.is-playing')).toHaveCount(
        0,
      );
    }
  });
}
for (const event of ['suspend', 'sinkchange']) {
  test(event + ' leaves Play available on a fresh clock', async ({ page }) => {
    const player = await delayed(page);
    await page.evaluate(() => window.transport.release());
    await expect.poll(() => starts(page)).toHaveLength(2);
    await page.evaluate(async (event) => {
      const ctx = window.transport.context!;
      if (event === 'suspend') await ctx.suspend();
      else ctx.dispatchEvent(new Event('sinkchange'));
    }, event);
    await expect(player.getByRole('alert')).toContainText('interrupted');
    await player
      .getByRole('button', { name: 'Play', exact: true })
      .press('Enter');
    await expect.poll(() => starts(page)).toHaveLength(4);
    await expect(player.getByRole('alert')).toHaveCount(0);
  });
}

test('a refused decode leaves the other voice playing and retry restores both', async ({
  page,
}) => {
  const player = await openPlayer(page);
  await page.evaluate(() => {
    window.transport.hold = false;
    const decode = AudioContext.prototype.decodeAudioData;
    let count = 0;
    AudioContext.prototype.decodeAudioData = async function (data) {
      if (++count === 2) throw new Error('Fictional failure');
      return decode.call(this, data);
    };
  });
  await player
    .getByRole('button', { name: 'Play', exact: true })
    .press('Enter');
  await expect(player.getByRole('alert')).toContainText('could not be decoded');
  await expect.poll(() => starts(page)).toHaveLength(1);
  await player
    .getByRole('button', { name: 'Pause', exact: true })
    .press('Enter');
  await player
    .getByRole('button', { name: 'Play', exact: true })
    .press('Enter');
  await expect.poll(() => starts(page)).toHaveLength(3);
  await expect(player.getByRole('alert')).toHaveCount(0);
});
