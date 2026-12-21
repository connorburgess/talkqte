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
for (const event of ['suspend', 'frozen clock']) {
  test(event + ' leaves Play available on a fresh clock', async ({ page }) => {
    const player = await delayed(page);
    await page.evaluate(() => window.transport.release());
    await expect.poll(() => starts(page)).toHaveLength(2);
    await page.evaluate(async (event) => {
      const ctx = window.transport.context!;
      if (event === 'suspend') await ctx.suspend();
      else
        Object.defineProperty(ctx, 'currentTime', { value: ctx.currentTime });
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

async function holdPreparation(
  page: Page,
  stage: 'read' | 'index',
  firstOnly = false,
) {
  const player = await openPlayer(page);
  await page.evaluate(
    ({ stage, firstOnly }) => {
      const probe = window.transport;
      probe.hold = false;
      const wait = new Promise<void>((resolve) => {
        probe.release = resolve;
      });
      document.body.dataset.waiting = '';
      function shouldHold() {
        if (firstOnly && document.body.dataset.waiting) return false;
        document.body.dataset.waiting = stage;
        return true;
      }
      if (stage === 'read') {
        const ipc = (
          window as unknown as {
            __TAURI_INTERNALS__: {
              invoke: (cmd: string, ...args: unknown[]) => Promise<unknown>;
            };
          }
        ).__TAURI_INTERNALS__;
        const invoke = ipc.invoke.bind(ipc);
        ipc.invoke = async (cmd, ...args) => {
          if (cmd === 'kept_meeting_audio' && shouldHold()) await wait;
          return invoke(cmd, ...args);
        };
      } else {
        const send = Worker.prototype.postMessage;
        Worker.prototype.postMessage = function (data, options) {
          const worker = this;
          if (!shouldHold())
            return Reflect.apply(send, worker, [data, options]);
          void wait.then(() => Reflect.apply(send, worker, [data, options]));
        };
      }
    },
    { stage, firstOnly },
  );
  await player
    .getByRole('button', { name: 'Play', exact: true })
    .press('Enter');
  await expect(page.locator('body')).toHaveAttribute('data-waiting', stage);
  return player;
}

for (const stage of ['read', 'index'] as const) {
  for (const reason of ['cancelled', 'timed-out']) {
    test(`Play retries a ${reason} ${stage} before the old reply arrives`, async ({
      page,
    }) => {
      const player = await holdPreparation(page, stage, true);
      if (reason === 'cancelled') {
        await player
          .getByRole('button', { name: 'Cancel playback' })
          .press('Enter');
      } else {
        await expect(player.getByRole('alert')).toContainText(
          'took too long to load',
          { timeout: 20000 },
        );
      }
      expect(await starts(page)).toEqual([]);
      const play = player.getByRole('button', { name: 'Play', exact: true });
      await play.press('Enter');
      await expect.poll(() => starts(page)).toHaveLength(2);
      await page.evaluate(() => window.transport.release());
      await player
        .getByRole('button', { name: 'Pause', exact: true })
        .press('Enter');
      await play.press('Enter');
      await expect.poll(() => starts(page)).toHaveLength(4);
      await expect(player.getByRole('alert')).toHaveCount(0);
      // Only the timeout case waits long enough for the other track to finish.
      if (reason === 'timed-out') {
        await expect
          .poll(() =>
            page.evaluate(
              () =>
                window.historyTest.calls.filter(
                  (call) => call.command === 'kept_meeting_audio',
                ).length,
            ),
          )
          .toBe(3);
      }
    });
  }
  for (const action of ['Pause', 'Track', 'Jump']) {
    test(
      action + ' while waiting for ' + stage + ' cancels the previous start',
      async ({ page }) => {
        const player = await holdPreparation(page, stage);
        if (action === 'Pause')
          await player
            .getByRole('button', { name: 'Cancel playback' })
            .press('Enter');
        if (action === 'Track')
          await player.getByRole('combobox').selectOption('call');
        if (action === 'Jump') await player.getByRole('slider').fill('2000');
        await page.evaluate(() => window.transport.release());
        if (action === 'Pause') {
          await expect(
            player.getByRole('button', { name: 'Play', exact: true }),
          ).toBeVisible();
          await page.waitForTimeout(250);
          expect(await starts(page)).toEqual([]);
          await player
            .getByRole('button', { name: 'Play', exact: true })
            .press('Enter');
        }
        await expect
          .poll(() => starts(page))
          .toHaveLength(action === 'Track' ? 1 : 2);
        await expect(player.getByRole('slider')).toHaveAttribute(
          'aria-valuetext',
          action === 'Jump' ? /^0:02/ : /^0:00/,
        );
      },
    );
  }
}
test('a slow read times out with a load message and no late start', async ({
  page,
}) => {
  const player = await holdPreparation(page, 'read');
  await expect(player.getByRole('alert')).toContainText(
    'took too long to load',
    { timeout: 20000 },
  );
  await page.evaluate(() => window.transport.release());
  await expect(
    player.getByRole('button', { name: 'Play', exact: true }),
  ).toBeVisible();
  expect(await starts(page)).toEqual([]);
});
test('device list changes alone do not interrupt, Pause suspends without an alert', async ({
  page,
}) => {
  const player = await delayed(page);
  await page.evaluate(() => window.transport.release());
  await expect.poll(() => starts(page)).toHaveLength(2);
  await page.evaluate(() => {
    navigator.mediaDevices?.dispatchEvent(new Event('devicechange'));
    window.transport.context!.dispatchEvent(new Event('sinkchange'));
  });
  await player
    .getByRole('button', { name: 'Pause', exact: true })
    .press('Enter');
  await expect
    .poll(() => page.evaluate(() => window.transport.context?.state))
    .toBe('suspended');
  await expect(player.getByRole('alert')).toHaveCount(0);
});
test('Play retries the chosen turn after interruption and suspends at its end', async ({
  page,
}) => {
  const player = await openPlayer(page);
  await page.evaluate(() => {
    const attempts: {
      samples: Float32Array;
      duration: number;
      ended: boolean;
    }[] = [];
    Object.assign(window, { attempts });
    const start = AudioBufferSourceNode.prototype.start;
    AudioBufferSourceNode.prototype.start = function (
      when = 0,
      offset = 0,
      duration,
    ) {
      const item = {
        samples: this.buffer!.getChannelData(0).slice(),
        duration: duration ?? this.buffer!.duration - offset,
        ended: false,
      };
      attempts.push(item);
      const stop = this.stop.bind(this);
      let stopAt = Infinity;
      this.stop = (at = 0) => {
        stopAt = at;
        stop(at);
      };
      this.addEventListener('ended', () => {
        item.ended = stopAt >= when + item.duration;
      });
      start.call(this, when, offset, duration);
    };
    window.transport.hold = false;
  });
  await page
    .getByRole('button', { name: /^Play 0:00/ })
    .first()
    .press('Enter');
  await expect.poll(() => starts(page)).toHaveLength(2);
  // Interrupt well inside the 500–2500 ms turn so continuing from the
  // displayed position cannot masquerade as replaying the whole turn.
  await expect(player.getByRole('slider')).toHaveAttribute(
    'aria-valuetext',
    /^0:01/,
  );
  await page.evaluate(() => window.transport.context!.suspend());
  await expect(player.getByRole('alert')).toContainText('interrupted');
  await player
    .getByRole('button', { name: 'Play', exact: true })
    .press('Enter');
  await expect(page.locator('.transcript-segment.is-playing')).toHaveCount(1);
  await expect(
    player.getByRole('button', { name: 'Play', exact: true }),
  ).toBeVisible();
  await expect
    .poll(() => page.evaluate(() => window.transport.context?.state))
    .toBe('suspended');
  const replay = await page.evaluate(() => {
    const { attempts } = window as unknown as {
      attempts: { samples: Float32Array; duration: number; ended: boolean }[];
    };
    return attempts.slice(2).map(({ samples, duration, ended }, i) => {
      const original = attempts[i].samples;
      return {
        sameStart:
          samples.length === original.length &&
          samples
            .subarray(0, 2048)
            .every((v, j) => Math.abs(v - original[j]) < 0.0001),
        endMs: 500 + duration * 1000,
        ended,
      };
    });
  });
  expect(replay).toEqual(
    Array(2).fill({ sameStart: true, endMs: 2500, ended: true }),
  );
});
test('a broken Call stops at the break while the microphone continues', async ({
  page,
}) => {
  const player = await openPlayer(page);
  await page.evaluate(() => {
    window.transport.hold = false;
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
      const value = await invoke(cmd, args, ...rest);
      if (cmd === 'kept_meeting_audio' && args.track === 'call') {
        const bytes = new Uint8Array(value as ArrayBuffer);
        let offset = 0;
        for (let i = 0; i < 20; i++)
          offset +=
            ((bytes[offset + 3] & 3) << 11) |
            (bytes[offset + 4] << 3) |
            (bytes[offset + 5] >> 5);
        bytes[offset] = 0;
      }
      return value;
    };
  });
  await player
    .getByRole('button', { name: 'Play', exact: true })
    .press('Enter');
  await expect.poll(() => starts(page)).toHaveLength(2);
  await expect(player.getByRole('alert')).toContainText(
    'Call audio cannot be played from 0:01',
  );
  await expect(player.getByRole('slider')).toHaveAttribute(
    'aria-valuetext',
    /^0:0[23]/,
  );
});

test('Play survives a Pause that finishes suspending the clock late', async ({
  page,
}) => {
  const player = await delayed(page);
  await page.evaluate(() => window.transport.release());
  await expect.poll(() => starts(page)).toHaveLength(2);
  await page.evaluate(() => {
    const ctx = window.transport.context!;
    const suspend = ctx.suspend.bind(ctx);
    const resume = ctx.resume.bind(ctx);
    const wait = new Promise<void>((resolve) => {
      window.transport.release = resolve;
    });
    ctx.suspend = async () => {
      document.body.dataset.suspending = 'yes';
      await wait;
      await suspend();
    };
    ctx.resume = () => {
      document.body.dataset.resuming = 'yes';
      return resume();
    };
  });
  await player
    .getByRole('button', { name: 'Pause', exact: true })
    .press('Enter');
  await expect(page.locator('body')).toHaveAttribute('data-suspending', 'yes');
  const position = player.getByRole('slider');
  const pausedAt = Number(await position.inputValue());
  await player
    .getByRole('button', { name: 'Play', exact: true })
    .press('Enter');
  await expect(page.locator('body')).toHaveAttribute('data-resuming', 'yes');
  await page.evaluate(() => window.transport.release());
  await expect.poll(() => starts(page)).toHaveLength(4);
  await expect
    .poll(() => page.evaluate(() => window.transport.context?.state))
    .toBe('running');
  // A clock can report running without advancing after a quick restart.
  await expect
    .poll(async () => Number(await position.inputValue()))
    .toBeGreaterThan(pausedAt);
  await expect(player.getByRole('alert')).toHaveCount(0);
});
