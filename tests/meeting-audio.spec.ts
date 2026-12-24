import { readFileSync } from 'node:fs';
import { join } from 'node:path';
import AxeBuilder from '@axe-core/playwright';
import { expect, test, type Page, type TestInfo } from '@playwright/test';
import type {} from './fixtures/native-microphone';
import type {} from './fixtures/native-meeting-history';

// Keep Tauri's default source restriction active for the indexing worker
// during browser checks while permitting Vite's dev-server script/HMR socket.
const tauriCsp = (
  JSON.parse(
    readFileSync(join(process.cwd(), 'src-tauri', 'tauri.conf.json'), 'utf8'),
  ) as { app: { security: { csp: string } } }
).app.security.csp
  .replace(/script-src [^;]+/, "script-src 'self' 'unsafe-inline'")
  .replace(
    /connect-src [^;]+/,
    "connect-src 'self' ws: http://127.0.0.1:* ws://127.0.0.1:*",
  );

// Playing a kept meeting's local audio recording. Fictional meetings and a
// synthetic tone only (tests/fixtures/audio/fictional-tone.aac, made from a
// generated sine wave); no recording of anyone is used.

const meeting = {
  title: 'Fictional allotment sync',
  startedAtMs: Date.UTC(2026, 10, 30, 9),
  durationMs: 900_000,
  sources: 'both',
  transcript: [
    { atMs: 2_000, label: 'you', text: 'The fictional rota has two gaps.' },
    { atMs: 4_000, label: 'them', text: 'I can take the Friday slot.' },
    // Inside the stand-in tone (about 5.35 s, whatever a part's declared
    // length), so the player can really seek there and play it.
    {
      atMs: 722_000,
      endMs: 724_000,
      label: 'you',
      text: 'Back after the break.',
    },
  ],
  notes: '',
  cues: [],
};

const parts = [
  {
    part: 0,
    offsetMs: 0,
    tracks: [
      { track: 'microphone', durationMs: 600_000 },
      { track: 'call', durationMs: 600_000 },
    ],
  },
  {
    part: 1,
    offsetMs: 720_000,
    tracks: [{ track: 'microphone', durationMs: 180_000 }],
  },
];

async function open(
  page: Page,
  withAudio: boolean,
  customMeeting = meeting,
  customParts = parts,
  navigation: 'pointer' | 'keyboard' = 'pointer',
  path = '/',
) {
  await page.addInitScript(
    ([item, audio]) => {
      const w = window as unknown as {
        standInMeetings: unknown[];
        standInAudio: unknown;
      };
      w.standInMeetings = [item];
      if (audio)
        w.standInAudio = { [(item as { title: string }).title]: audio };
    },
    [customMeeting, withAudio ? customParts : null] as const,
  );
  await page.route('**/*', async (route) => {
    if (route.request().resourceType() !== 'document') return route.continue();
    const response = await route.fetch();
    await route.fulfill({
      response,
      headers: {
        ...response.headers(),
        'content-security-policy': tauriCsp,
      },
      body: (await response.text()).replace(
        '/src/main.tsx',
        '/tests/fixtures/native-microphone.ts',
      ),
    });
  });
  await page.goto(path);
  const nav = page.getByRole('button', { name: 'Meetings', exact: true });
  const item = page
    .getByRole('list', { name: 'Meetings' })
    .getByRole('button', {
      name: new RegExp('^' + customMeeting.title),
    });
  if (navigation === 'keyboard') {
    await nav.press('Enter');
    await item.press('Enter');
  } else {
    await nav.click();
    await item.click();
  }
  await page.evaluate(() => {
    if (!window.timingClock) return;
    const ipc = (
      window as unknown as {
        __TAURI_INTERNALS__: {
          invoke: (cmd: string, ...args: unknown[]) => Promise<unknown>;
        };
      }
    ).__TAURI_INTERNALS__;
    const invoke = ipc.invoke.bind(ipc);
    ipc.invoke = async (cmd, ...args) => {
      const value = await invoke(cmd, ...args);
      if (cmd !== 'kept_meeting_audio') return value;
      const data = new Uint8Array(value as ArrayBuffer);
      const n = ((data[3] & 3) << 11) | (data[4] << 3) | (data[5] >> 5);
      const extended = new Uint8Array(n * window.timingClock.frames);
      // Stamp the absolute end sample in each synthetic payload. The
      // controlled decoder can then identify seeks independently of the UI.
      const rate = [
        96000, 88200, 64000, 48000, 44100, 32000, 24000, 22050, 16000, 12000,
        11025, 8000, 7350,
      ][(data[2] >>> 2) & 15];
      const view = new DataView(extended.buffer);
      for (let i = 0; i < extended.length; i += n) {
        extended.set(data.subarray(0, n), i);
        view.setUint32(
          i + n - 4,
          Math.round(((i / n + 1) * 1024 * 16000) / rate),
        );
      }
      return extended.buffer;
    };
  });
  // Opening a meeting moves focus to Back on the next animation frame; a
  // keyboard step taken before then can have its Enter land on Back.
  await expect(
    page.getByRole('button', { name: 'Back to meetings', exact: true }),
  ).toBeFocused();
}

for (const [os, name] of [
  ['windows', 'Windows'],
  ['linux', 'Linux'],
] as const) {
  test(`${name}: the player and the Meetings page say this computer, never this Mac`, async ({
    page,
  }) => {
    await open(page, true, meeting, parts, 'pointer', `/?platform=${os}`);
    const player = page.getByRole('region', { name: 'Audio' });
    await expect(player).toContainText(
      "Kept only on this computer. Click a turn's time to play that turn.",
    );
    await expect(player).not.toContainText('Mac');
    await page
      .getByRole('button', { name: 'Back to meetings', exact: true })
      .click();
    await expect(
      page.getByText('Saved locally on this computer.'),
    ).toBeVisible();
    await expect(page.getByText('Saved locally on this Mac.')).toHaveCount(0);
  });
}

const audioCalls = (page: Page) =>
  page.evaluate(() =>
    window.historyTest.calls
      .filter((call) => call.command === 'kept_meeting_audio')
      .map((call) => call.args),
  );

test('a meeting with audio has a plain player: both tracks mixed by default, or one', async ({
  page,
}) => {
  // Saved notes and the player coexist through every playback update.
  let duplicateKeys = 0;
  page.on('console', (message) => {
    if (message.text().includes('two children with the same key'))
      duplicateKeys++;
  });
  await open(page, true);
  const player = page.getByRole('region', { name: 'Audio' });
  await expect(player).toContainText(
    "Kept only on this Mac. Click a turn's time to play that turn.",
  );
  const track = player.getByRole('combobox', { name: 'Track' });
  await expect(track).toHaveValue('both');
  await expect(track.locator('option')).toHaveText([
    'Microphone',
    'Call',
    'Both, mixed',
  ]);
  await expect(player).toContainText('0:00 / 15:00');
  const axe = await new AxeBuilder({ page })
    .include('.meeting-audio')
    .withTags(['wcag2a', 'wcag2aa', 'wcag21aa', 'wcag22aa'])
    .disableRules(['color-contrast'])
    .analyze();
  expect(axe.violations).toEqual([]);

  await player.getByRole('button', { name: 'Play' }).click();
  await expect(player.getByRole('button', { name: 'Pause' })).toBeVisible();
  await expect(player.getByRole('alert')).toHaveCount(0);
  // Both tracks of the first part, each fetched once, as bytes.
  expect(await audioCalls(page)).toEqual([
    { id: expect.any(String), part: 0, track: 'microphone' },
    { id: expect.any(String), part: 0, track: 'call' },
  ]);
  await player.getByRole('button', { name: 'Pause' }).click();
  await expect(player.getByRole('button', { name: 'Play' })).toBeVisible();

  // One track only.
  await track.selectOption('call');
  await player.getByRole('button', { name: 'Play' }).click();
  await expect(player.getByRole('button', { name: 'Pause' })).toBeVisible();
  await expect(player.getByRole('alert')).toHaveCount(0);
  expect(await audioCalls(page)).toHaveLength(2);
  expect(duplicateKeys).toBe(0);
});

test('a line’s time plays from there, in the part of the meeting it belongs to', async ({
  page,
}) => {
  await open(page, true);
  const transcript = page.getByRole('region', { name: /Transcript/ });
  // The line after the resume lives in the second part.
  await transcript.getByRole('button', { name: /^Play 12:02/ }).click();
  const player = page.getByRole('region', { name: 'Audio' });
  await expect(player.getByRole('button', { name: 'Pause' })).toBeVisible();
  await expect(player.getByRole('alert')).toHaveCount(0);
  // The clock follows the media, so it reads the line's time or just past
  // it, never the part's start (12:00).
  await expect(player).toContainText(/12:0[234] \/ 15:00/);
  // It plays that line only, then stops at its end.
  await expect(player.getByRole('button', { name: 'Play' })).toBeVisible({
    timeout: 5_000,
  });
  await expect(player).toContainText('12:04 / 15:00');
  await expect(player.getByRole('alert')).toHaveCount(0);
  expect(await audioCalls(page)).toEqual([
    { id: expect.any(String), part: 1, track: 'microphone' },
  ]);
});

test('a part that joined the meeting late plays in its place, by its own number', async ({
  page,
}) => {
  // The later part was moved in first, so it has the lower number.
  const [first, second] = parts;
  await open(page, true, meeting, [
    { ...first, part: 1 },
    { ...second, part: 0 },
  ]);
  const transcript = page.getByRole('region', { name: /Transcript/ });
  const player = page.getByRole('region', { name: 'Audio' });
  await transcript.getByRole('button', { name: /^Play 12:02/ }).click();
  await expect(player.getByRole('button', { name: 'Pause' })).toBeVisible();
  await expect(player).toContainText(/12:0[234] \/ 15:00/);
  await expect(player.getByRole('button', { name: 'Play' })).toBeVisible({
    timeout: 5_000,
  });
  await expect(player.getByRole('alert')).toHaveCount(0);
  expect(await audioCalls(page)).toEqual([
    { id: expect.any(String), part: 0, track: 'microphone' },
  ]);

  // A line before the break plays the part that starts the meeting.
  await transcript.getByRole('button', { name: /^Play 0:02/ }).click();
  await expect(player.getByRole('button', { name: 'Pause' })).toBeVisible();
  await expect(player.getByRole('alert')).toHaveCount(0);
  expect((await audioCalls(page)).slice(1)).toEqual([
    { id: expect.any(String), part: 1, track: 'microphone' },
    { id: expect.any(String), part: 1, track: 'call' },
  ]);
});

test('a meeting without audio shows no player and plain times', async ({
  page,
}) => {
  await open(page, false);
  await expect(page.getByRole('region', { name: 'Audio' })).toHaveCount(0);
  await expect(
    page.getByRole('button', { name: /^(Play|Pause) \d/ }),
  ).toHaveCount(0);
  expect(await audioCalls(page)).toEqual([]);
});

test('clicking a turn time plays only that turn, highlights it, toggles pause, and top Play continues past it', async ({
  page,
}) => {
  const timedMeeting = {
    title: 'Fictional turn-range check',
    startedAtMs: Date.UTC(2026, 10, 30, 10),
    durationMs: 60_000,
    sources: 'microphone',
    transcript: [
      { atMs: 500, label: 'you', text: 'Fictional opening question.' },
      { atMs: 1_200, label: 'you', text: 'And a quick follow-up.' },
      { atMs: 3_000, label: 'them', text: 'Fictional reply after that turn.' },
    ],
    notes: '',
    cues: [],
  };
  const singlePart = [
    {
      part: 0,
      offsetMs: 0,
      tracks: [{ track: 'microphone', durationMs: 60_000 }],
    },
  ];
  await open(page, true, timedMeeting, singlePart);

  const player = page.getByRole('region', { name: 'Audio' });
  const transcript = page.getByRole('region', { name: /Transcript/ });
  const turns = transcript.locator('.transcript-segment');
  const firstTurn = turns.nth(0);
  const secondTurn = turns.nth(1);

  // Clicking a turn plays only that turn (~0.5s -> 2.7s), highlights it, and stops before 5.35s track end.
  await firstTurn.getByRole('button', { name: 'Play 0:00–0:01' }).click();
  await expect(player.getByRole('button', { name: 'Pause' })).toBeVisible();
  await expect(firstTurn).toHaveClass(/is-playing/);
  await expect(secondTurn).not.toHaveClass(/is-playing/);
  // The name says Play or Pause; it is not also a pressed toggle, which
  // would read "Pause 0:00–0:01, pressed".
  await expect(
    firstTurn.getByRole('button', { name: 'Pause 0:00–0:01' }),
  ).not.toHaveAttribute('aria-pressed');

  // Playback automatically pauses at the turn boundary (~0:02–0:03), well before 0:04.
  await expect(player.getByRole('button', { name: 'Play' })).toBeVisible({
    timeout: 5_000,
  });
  await expect(firstTurn).not.toHaveClass(/is-playing/);
  await expect(
    firstTurn.getByRole('button', { name: 'Play 0:00–0:01' }),
  ).not.toHaveAttribute('aria-pressed');
  await expect(player).toContainText(/0:0[23] \/ 1:00/);

  // Clicking the active turn's timestamp button again toggles pause immediately.
  await firstTurn.getByRole('button', { name: 'Play 0:00–0:01' }).click();
  const pauseTurnButton = firstTurn.getByRole('button', {
    name: 'Pause 0:00–0:01',
  });
  await expect(pauseTurnButton).toBeVisible();
  await pauseTurnButton.click();
  await expect(player.getByRole('button', { name: 'Play' })).toBeVisible();
  await expect(firstTurn).not.toHaveClass(/is-playing/);
  await expect(
    firstTurn.getByRole('button', { name: 'Play 0:00–0:01' }),
  ).not.toHaveAttribute('aria-pressed');

  // Top Play clears any active turn boundary and continues smoothly past the turn boundary.
  await player.getByRole('button', { name: 'Play' }).click();
  await expect(player.getByRole('button', { name: 'Pause' })).toBeVisible();
  await expect(player).toContainText(/0:0[45] \/ 1:00/, { timeout: 6_000 });
});

// Freeze only the audio clock. The player still indexes a real synthetic
// stream and schedules its normal pieces. Advance the clock and deliver
// ended events together to make turn-boundary assertions deterministic.
declare global {
  interface Window {
    timingClock: {
      time: number;
      starts: {
        firstSample: number;
        when: number;
        end: number;
        done: () => void;
      }[];
      frames: number;
    };
  }
}
async function installControlledAudio(page: Page, frames = 1000) {
  await page.addInitScript((frames) => {
    const clock: Window['timingClock'] = (window.timingClock = {
      time: 0,
      starts: [],
      frames,
    });
    window.AudioContext = class extends EventTarget {
      state = 'running';
      sampleRate = 16000;
      get currentTime() {
        return clock.time;
      }
      async suspend() {}
      async resume() {}
      async close() {}
      createGain() {
        return {
          connect() {},
          gain: {
            setValueAtTime() {},
            linearRampToValueAtTime() {},
            cancelScheduledValues() {},
          },
        };
      }
      createBuffer(channels: number, count: number, rate: number) {
        return new AudioBuffer({
          numberOfChannels: channels,
          length: count,
          sampleRate: rate,
        });
      }
      async decodeAudioData(bytes: ArrayBuffer) {
        const pcm = this.createBuffer(1, 16000 * 10, 16000);
        const end = new DataView(bytes).getUint32(bytes.byteLength - 4);
        const samples = pcm.getChannelData(0);
        for (let i = 0; i < samples.length; i++)
          samples[i] = end - samples.length + i;
        return pcm;
      }
      createBufferSource() {
        const source = {
          onended: null as null | (() => void),
          buffer: null as AudioBuffer | null,
          connect() {},
          disconnect() {},
          start(when: number) {
            entry.firstSample = source.buffer!.getChannelData(0)[0];
            entry.when = when;
            entry.end = when + source.buffer!.duration;
            clock.starts.push(entry);
          },
          stop() {
            clock.starts = clock.starts.filter((x) => x !== entry);
          },
        };
        const entry = {
          firstSample: 0,
          when: 0,
          end: 0,
          done: () => source.onended?.(),
        };
        return source;
      }
    } as unknown as typeof AudioContext;
  }, frames);
}
async function positionControlledAudio(page: Page, seconds: number) {
  await page.waitForFunction(() => window.timingClock.starts.length > 0);
  await page.evaluate((at) => {
    const clock = window.timingClock;
    const position =
      Number(
        document.querySelector<HTMLInputElement>('.meeting-audio input')!.value,
      ) / 1000;
    clock.time =
      (clock.time < clock.starts[0].when &&
      clock.starts[0].when - clock.time < 0.1
        ? clock.starts[0].when
        : clock.time) +
      at -
      position;
    const ended = clock.starts.filter((n) => n.end <= clock.time);
    clock.starts = clock.starts.filter((n) => n.end > clock.time);
    ended.forEach((n) => n.done());
  }, seconds);
}
async function captureTimingState(page: Page, info: TestInfo, state: string) {
  for (const width of [1320, 390]) {
    await page.setViewportSize({ width, height: width === 390 ? 844 : 880 });
    await expect
      .poll(() =>
        page.evaluate(
          () => document.documentElement.scrollWidth <= window.innerWidth,
        ),
      )
      .toBe(true);
    await page.screenshot({
      path: info.outputPath(state + '-' + width + '.png'),
      fullPage: true,
    });
  }
}

const timingMeeting = {
  ...meeting,
  title: 'Fictional garden timing',
  durationMs: 60_000,
  sources: 'both',
  transcript: [
    {
      atMs: 10_000,
      endMs: 19_000,
      label: 'you',
      text: 'The fictional garden rota is ready.',
    },
    {
      atMs: 20_000,
      endMs: 28_000,
      label: 'you',
      text: 'Please check the east bed, seed labels, and watering schedule before we finish.',
    },
    {
      atMs: 31_000,
      endMs: 35_000,
      label: 'them',
      text: 'I will update the fictional rota tomorrow.',
    },
  ],
};
const timingParts = [
  {
    part: 0,
    offsetMs: 0,
    tracks: [{ track: 'microphone', durationMs: 60_000 }],
  },
];

test('keyboard reported timing plays the full grouped utterance then stops, preserving toggle and top Play', async ({
  page,
}, testInfo) => {
  await installControlledAudio(page);
  await open(page, true, timingMeeting, timingParts, 'keyboard');
  const transcript = page.getByRole('region', { name: /Transcript/ });
  const turn = transcript.locator('.transcript-segment').first();
  const player = page.getByRole('region', { name: 'Audio' });
  await turn
    .getByRole('button', { name: 'Play 0:10–0:28', exact: true })
    .press('Enter');
  await positionControlledAudio(page, 21.6);
  await expect(player).toContainText('0:21 / 1:00');
  await expect(
    player.getByRole('button', { name: 'Pause', exact: true }),
  ).toBeVisible();
  await expect(turn).toHaveClass(/is-playing/);
  await captureTimingState(page, testInfo, 'known-end');
  await turn
    .getByRole('button', { name: 'Pause 0:10–0:28', exact: true })
    .press('Enter');
  await expect(
    player.getByRole('button', { name: 'Play', exact: true }),
  ).toBeVisible();
  await turn
    .getByRole('button', { name: 'Play 0:10–0:28', exact: true })
    .press('Enter');
  await positionControlledAudio(page, 28.1);
  await expect(
    player.getByRole('button', { name: 'Play', exact: true }),
  ).toBeVisible();
  await expect(player).toContainText('0:28 / 1:00');
  await expect(player.getByRole('alert')).toHaveCount(0);
  await player
    .getByRole('button', { name: 'Play', exact: true })
    .press('Enter');
  await positionControlledAudio(page, 32);
  await expect(player).toContainText('0:32 / 1:00');
  await expect(
    player.getByRole('button', { name: 'Pause', exact: true }),
  ).toBeVisible();
});

// Hosted pointer coverage is separate from the keyboard/rendered cases above.
// Controlled Audio checks transport boundaries, not codec/device/acoustic output.
for (const viewport of [
  { width: 1320, height: 880 },
  { width: 390, height: 844 },
]) {
  test(`pointer reported timing plays and restarts the full grouped turn at ${viewport.width}px`, async ({
    page,
  }) => {
    await page.setViewportSize(viewport);
    await installControlledAudio(page);
    const bothParts = [
      {
        part: 0,
        offsetMs: 0,
        tracks: [
          { track: 'microphone', durationMs: 60_000 },
          { track: 'call', durationMs: 60_000 },
        ],
      },
    ];
    await open(page, true, timingMeeting, bothParts);
    const transcript = page.getByRole('region', { name: /Transcript/ });
    const turn = transcript.locator('.transcript-segment').first();
    const player = page.getByRole('region', { name: 'Audio' });
    const playTurn = () =>
      turn.getByRole('button', { name: 'Play 0:10–0:28', exact: true });
    const pauseTurn = () =>
      turn.getByRole('button', { name: 'Pause 0:10–0:28', exact: true });
    const activeTracks = () =>
      page.evaluate(
        () =>
          window.timingClock.starts.filter(
            (n) => n.when === window.timingClock.starts[0]?.when,
          ).length,
      );
    await expect(player.getByRole('combobox', { name: 'Track' })).toHaveValue(
      'both',
    );
    await playTurn().click();
    await expect.poll(activeTracks).toBe(2);
    await expect(player).toContainText('0:10 / 1:00');
    expect(await audioCalls(page)).toEqual([
      { id: expect.any(String), part: 0, track: 'microphone' },
      { id: expect.any(String), part: 0, track: 'call' },
    ]);
    await positionControlledAudio(page, 21.6);
    await expect(player).toContainText('0:21 / 1:00');
    await expect(pauseTurn()).not.toHaveAttribute('aria-pressed');
    await expect(turn).toHaveClass(/is-playing/);

    // Activation adds segment padding: resolve each locator afresh so ordinary
    // pointer hit-testing covers the changed layout, including narrow wrapping.
    await pauseTurn().click();
    await expect(
      player.getByRole('button', { name: 'Play', exact: true }),
    ).toBeVisible();
    await expect.poll(activeTracks).toBe(0);
    await playTurn().click();
    await expect.poll(activeTracks).toBe(2);
    await expect(player).toContainText('0:10 / 1:00');
    await positionControlledAudio(page, 28.1);
    await expect(
      player.getByRole('button', { name: 'Play', exact: true }),
    ).toBeVisible();
    await expect(player).toContainText('0:28 / 1:00');
    await expect(turn).not.toHaveClass(/is-playing/);
    await expect(playTurn()).not.toHaveAttribute('aria-pressed');
    await expect.poll(activeTracks).toBe(0);
    await expect(player.getByRole('alert')).toHaveCount(0);
    expect(await audioCalls(page)).toHaveLength(2);
  });
}

test('keyboard approximate replay is labelled and unavailable bounds preserve explicit Audio Play', async ({
  page,
}, testInfo) => {
  await page.setViewportSize({ width: 390, height: 844 });
  await installControlledAudio(page);
  const legacy = {
    ...timingMeeting,
    transcript: timingMeeting.transcript.map(
      ({ endMs: _end, ...line }) => line,
    ),
  };
  await open(page, true, legacy, timingParts, 'keyboard');
  const transcript = page.getByRole('region', { name: /Transcript/ });
  await expect(
    transcript.getByText('Approximate', { exact: true }),
  ).toHaveCount(2);
  await transcript
    .getByRole('button', { name: 'Play 0:10–0:20 (approximate)', exact: true })
    .focus();
  await page.keyboard.press('Enter');
  await positionControlledAudio(page, 29);
  const player = page.getByRole('region', { name: 'Audio' });
  await expect(player).toContainText('0:29 / 1:00');
  await positionControlledAudio(page, 31.1);
  await expect(
    player.getByRole('button', { name: 'Play', exact: true }),
  ).toBeVisible();
  await expect(player).toContainText('0:31 / 1:00');
  await captureTimingState(page, testInfo, 'approximate');
});

test('keyboard early source EOF reports actual position instead of a completed requested range', async ({
  page,
}, testInfo) => {
  await installControlledAudio(page, 360);
  await open(page, true, timingMeeting, timingParts, 'keyboard');
  await page
    .getByRole('button', { name: 'Play 0:10–0:28', exact: true })
    .press('Enter');
  await positionControlledAudio(page, 23.1);
  const player = page.getByRole('region', { name: 'Audio' });
  await expect(
    player.getByRole('button', { name: 'Play', exact: true }),
  ).toBeVisible();
  await expect(player).toContainText('0:23 / 1:00');
  await expect(player.getByRole('alert')).toContainText(
    'ended before the replay boundary',
  );
  expect(await page.evaluate(() => window.timingClock.starts.length)).toBe(0);
  await captureTimingState(page, testInfo, 'early-eof');
});

test('keyboard unknown final turn without a trustworthy audio extent cannot start unbounded replay', async ({
  page,
}, testInfo) => {
  await installControlledAudio(page);
  const legacy = {
    ...timingMeeting,
    transcript: [
      { atMs: 10_000, label: 'you', text: 'The fictional garden has a gate.' },
    ],
  };
  await open(
    page,
    true,
    legacy,
    [{ ...timingParts[0], tracks: [{ track: 'microphone', durationMs: 0 }] }],
    'keyboard',
  );
  await expect(
    page.getByRole('button', { name: 'Bounded replay unavailable for 0:10' }),
  ).toBeDisabled();
  await expect(
    page.getByText('Replay unavailable · use Audio Play'),
  ).toBeVisible();
  const player = page.getByRole('region', { name: 'Audio' });
  await expect(
    player.getByRole('button', { name: 'Play', exact: true }),
  ).toBeEnabled();
  await captureTimingState(page, testInfo, 'unavailable');
});

test('a short recording advances to a resumed part and stops at its natural end', async ({
  page,
}) => {
  const short = [0, 2500].map((offsetMs, part) => ({
    part,
    offsetMs,
    tracks: ['microphone', 'call'].map((track) => ({
      track,
      durationMs: 1400,
    })),
  }));
  await open(page, true, meeting, short);
  await page.evaluate(() => {
    const scheduled: { when: number; duration: number; ended: boolean }[] = [];
    Object.assign(window, { scheduled });
    const start = AudioBufferSourceNode.prototype.start;
    AudioBufferSourceNode.prototype.start = function (
      when = 0,
      offset = 0,
      duration,
    ) {
      const item = {
        when,
        duration: duration ?? this.buffer!.duration - offset,
        ended: false,
      };
      scheduled.push(item);
      // The ended event can arrive inside the final render quantum.
      // Check the scheduled end and detect any earlier explicit stop.
      let stopAt = Infinity;
      const stop = this.stop.bind(this);
      this.stop = (at = 0) => {
        stopAt = at;
        stop(at);
      };
      this.addEventListener('ended', () => {
        item.ended = stopAt >= when + item.duration;
      });
      start.call(this, when, offset, duration);
    };
  });
  const player = page.getByRole('region', { name: 'Audio', exact: true });
  await player
    .getByRole('button', { name: 'Play', exact: true })
    .press('Enter');
  await expect(
    player.getByRole('button', { name: 'Pause', exact: true }),
  ).toBeVisible();
  await expect
    .poll(async () =>
      (await audioCalls(page)).map((x) => (x as { part: number }).part),
    )
    .toEqual([0, 0, 1, 1]);
  await expect(player.getByRole('slider')).toHaveAttribute(
    'aria-valuetext',
    '0:03 of 0:03',
  );
  await expect(
    player.getByRole('button', { name: 'Play', exact: true }),
  ).toBeVisible();
  const scheduled = await page.evaluate(
    () =>
      (
        window as unknown as {
          scheduled: { when: number; duration: number; ended: boolean }[];
        }
      ).scheduled,
  );
  expect(scheduled).toHaveLength(4);
  for (const [index, node] of scheduled.entries()) {
    const part = short[Math.floor(index / 2)];
    expect(node.when).toBe(scheduled[index - (index % 2)].when);
    expect(node.ended).toBe(true);
    expect(part.offsetMs + node.duration * 1000).toBeCloseTo(
      index < 2 ? 1400 : 3900,
      5,
    );
  }
  await expect(player.getByRole('alert')).toHaveCount(0);
  await player
    .getByRole('button', { name: 'Play', exact: true })
    .press('Enter');
  await expect(
    player.getByRole('button', { name: 'Pause', exact: true }),
  ).toBeVisible();
  await expect(player.getByRole('slider')).toHaveAttribute(
    'aria-valuetext',
    '0:00 of 0:03',
  );
});

for (const width of [390, 1440]) {
  for (const audio of [true, false]) {
    test(
      'Name speakers in a saved meeting at ' + width + ' audio ' + audio,
      async ({ page }) => {
        await page.setViewportSize({ width, height: 844 });
        if (audio) await installControlledAudio(page);
        const saved = {
          ...meeting,
          transcript: [
            {
              atMs: 1000,
              endMs: 1900,
              label: 'them',
              speakerId: 0,
              text: 'Hello.',
            },
            {
              atMs: 2000,
              endMs: 5000,
              label: 'them',
              speakerId: 0,
              text: 'The greenhouse roof needs repairs.',
            },
            {
              atMs: 5100,
              endMs: 5500,
              label: 'them',
              speakerId: 0,
              text: 'Yes.',
            },
          ],
        };
        await open(page, audio, saved);
        const trigger = page.getByRole('button', { name: 'Name speakers (1)' });
        await trigger.click();
        const list = page.getByRole('region', { name: 'Name speakers' });
        const play = list.getByRole('button', { name: /Play excerpt/ });
        if (audio) {
          await play.click();
          await expect(
            list.getByRole('button', { name: /Pause excerpt/ }),
          ).toBeVisible();
          await expect(list).toContainText(
            'The greenhouse roof needs repairs.',
          );
          const player = page.getByRole('region', { name: 'Audio' });
          const turn = page
            .locator('.transcript-segment')
            .filter({ hasText: 'greenhouse roof' });
          await expect(turn).toHaveClass(/is-playing/);
          await expect(player.getByRole('slider')).toHaveValue('2000');
          await page.waitForFunction(
            () => window.timingClock.starts.length === 2,
          );
          const spans = await page.evaluate(() =>
            window.timingClock.starts.map((n) => ({
              first: n.firstSample,
              duration: n.end - n.when,
            })),
          );
          expect(spans).toHaveLength(2);
          for (const span of spans) {
            expect(span.first).toBe(2 * 16000);
            expect(span.duration).toBeCloseTo(3, 5);
          }
          await positionControlledAudio(page, 5.1);
          await expect(play).toBeVisible();
          await expect(player.getByRole('slider')).toHaveValue('5000');
          await expect(turn).not.toHaveClass(/is-playing/);
          await expect(player.getByRole('alert')).toHaveCount(0);
        } else await expect(play).toHaveCount(0);
        await list.getByRole('button', { name: 'Rename Speaker 1' }).click();
        const input = list.getByRole('textbox');
        const savedName = 'นิด'.repeat(20);
        await input.fill(savedName);
        await page.evaluate(() =>
          window.historyTest.failNext('Fictional save failure.'),
        );
        await input.press('Enter');
        await expect(list.getByRole('alert')).toContainText(
          'Fictional save failure',
        );
        await expect(input).toHaveValue(savedName);
        await expect(input).toBeFocused();
        await page.keyboard.press('Enter');
        await expect(list).toContainText('All speakers named');
        await list.getByRole('button', { name: /^Rename/ }).press('Escape');
        const segment = page.locator('.transcript-segment').first();
        await segment.getByRole('button', { name: /^Rename/ }).click();
        const inline = segment.getByRole('textbox');
        await inline.fill('Alex');
        await page.evaluate(() =>
          window.historyTest.failNext('Fictional inline failure.'),
        );
        await inline.press('Enter');
        await expect(segment.getByRole('alert')).toContainText(
          'Fictional inline failure',
        );
        await expect(inline).toHaveValue('Alex');
        await expect(inline).toBeFocused();
        await page.keyboard.press('Enter');
        await expect(
          segment.getByRole('button', { name: 'Rename Alex' }),
        ).toBeVisible();
        await page
          .getByRole('button', { name: 'Back to meetings', exact: true })
          .click();
        await page
          .getByRole('list', { name: 'Meetings' })
          .getByRole('button', { name: /^Fictional allotment sync/ })
          .click();
        await expect(
          page.getByRole('button', { name: 'Rename Alex' }).first(),
        ).toBeVisible();
        await expect(
          page.getByRole('button', { name: /Name speakers/ }),
        ).toHaveCount(0);
      },
    );
  }
}

test('Name speakers excludes saved echoes and microphone lines and bounds older excerpts', async ({
  page,
}) => {
  const saved = {
    ...meeting,
    speakerMerges: { 2: 0 },
    transcript: [
      { atMs: 0, label: 'you', text: 'Microphone only.' },
      {
        atMs: 100,
        label: 'them',
        speakerId: 4,
        echo: true,
        text: 'A likely echo.',
      },
      { atMs: 200, label: 'them', speakerId: 0, text: 'Yes.' },
      { atMs: 500, label: 'them', speakerId: 2, text: 'The merged excerpt.' },
      { atMs: 900000, label: 'them', speakerId: 1, text: 'Last line.' },
    ],
  };
  await open(page, true, saved);
  await page.getByRole('button', { name: 'Name speakers (2)' }).click();
  const list = page.getByRole('region', { name: 'Name speakers' });
  await expect(list.getByRole('button', { name: /^Rename/ })).toHaveText([
    'Speaker 1',
    'Speaker 2',
  ]);
  await expect(list).toContainText('The merged excerpt.');
  await expect(
    list.getByRole('button', {
      name: 'Play excerpt for Speaker 1 (approximate)',
      exact: true,
    }),
  ).toBeEnabled();
  await expect(
    list.getByRole('button', {
      name: 'Play excerpt for Speaker 2 (unavailable)',
      exact: true,
    }),
  ).toBeDisabled();
  for (const id of [1, 2]) {
    await list.getByRole('button', { name: 'Rename Speaker ' + id }).click();
    const field = list.getByRole('textbox');
    await field.fill('Amal');
    await field.press('Enter');
    await expect(
      list.getByRole('button', {
        name: 'Rename Amal (Speaker ' + id + ')',
        exact: true,
      }),
    ).toBeVisible();
    await expect(
      list.getByRole('button', {
        name: 'Play excerpt for Amal (Speaker ' + id + ')',
      }),
    ).toBeVisible();
  }
});

test('Name speakers leaves typing in Search alone after a delayed failure', async ({
  page,
}) => {
  const saved = {
    ...meeting,
    transcript: [
      { atMs: 1000, label: 'them', speakerId: 0, text: 'Greenhouse roof.' },
    ],
  };
  await open(page, false, saved);
  await page.evaluate(() => {
    const ipc = (
      window as unknown as {
        __TAURI_INTERNALS__: {
          invoke: (cmd: string, ...args: unknown[]) => Promise<unknown>;
        };
      }
    ).__TAURI_INTERNALS__;
    const invoke = ipc.invoke.bind(ipc);
    ipc.invoke = (cmd, ...args) =>
      cmd === 'rename_kept_meeting_speaker'
        ? new Promise((_, reject) => {
            window.addEventListener(
              'reject-rename',
              () => reject('Fictional delayed failure.'),
              { once: true },
            );
          })
        : invoke(cmd, ...args);
  });
  await page.getByRole('button', { name: 'Name speakers (1)' }).click();
  const list = page.getByRole('region', { name: 'Name speakers' });
  await list.getByRole('button', { name: 'Rename Speaker 1' }).click();
  const editor = list.getByRole('textbox');
  await editor.fill('Amal');
  await editor.press('Enter');
  await expect(editor).toBeDisabled();
  const search = page.getByRole('searchbox', { name: 'Find in transcript' });
  await search.fill('Green');
  await page.evaluate(() => window.dispatchEvent(new Event('reject-rename')));
  await expect(list.getByRole('alert')).toContainText(
    'Fictional delayed failure',
  );
  await expect(editor).toBeEnabled();
  await expect(search).toBeFocused();
  await page.keyboard.type('house');
  await expect(search).toHaveValue('Greenhouse');
  await expect(editor).toHaveValue('Amal');
  await expect(list.getByRole('alert')).toBeVisible();
});
