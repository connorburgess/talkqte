import { readFileSync } from 'node:fs';
import { join } from 'node:path';
import AxeBuilder from '@axe-core/playwright';
import { expect, test, type Page, type TestInfo } from '@playwright/test';
import type {} from './fixtures/native-microphone';
import type {} from './fixtures/native-meeting-history';

// Keep Tauri's production CSP (specifically default-src and media-src) active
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
  await page.goto('/');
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
  await expect(
    firstTurn.getByRole('button', { name: 'Pause 0:00–0:01' }),
  ).toHaveAttribute('aria-pressed', 'true');

  // Playback automatically pauses at the turn boundary (~0:02–0:03), well before 0:04.
  await expect(player.getByRole('button', { name: 'Play' })).toBeVisible({
    timeout: 5_000,
  });
  await expect(firstTurn).not.toHaveClass(/is-playing/);
  await expect(
    firstTurn.getByRole('button', { name: 'Play 0:00–0:01' }),
  ).toHaveAttribute('aria-pressed', 'false');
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
  ).toHaveAttribute('aria-pressed', 'false');

  // Top Play clears any active turn boundary and continues smoothly past the turn boundary.
  await player.getByRole('button', { name: 'Play' }).click();
  await expect(player.getByRole('button', { name: 'Pause' })).toBeVisible();
  await expect(player).toContainText(/0:0[45] \/ 1:00/, { timeout: 6_000 });
});

// Deterministic software transport only: no codec/device/acoustic acceptance.
async function installControlledAudio(page: Page) {
  await page.addInitScript(() => {
    const instances: ControlledAudio[] = [];
    class ControlledAudio {
      currentTime = 0;
      ended = false;
      paused = true;
      src = '';
      preload = '';
      // Always ready and never seeking, so the player's readiness wait
      // passes at once; the timing tests drive position by hand.
      readyState = 4;
      seeking = false;
      error = null;
      constructor() {
        instances.push(this);
      }
      addEventListener() {}
      removeEventListener() {}
      load() {}
      play() {
        this.paused = false;
        return Promise.resolve();
      }
      pause() {
        this.paused = true;
      }
      removeAttribute(name: string) {
        if (name === 'src') this.src = '';
      }
    }
    Object.defineProperty(window, 'Audio', {
      value: ControlledAudio,
      configurable: true,
    });
    (window as unknown as { timingAudio: ControlledAudio[] }).timingAudio =
      instances;
  });
}

async function positionControlledAudio(
  page: Page,
  seconds: number,
  ended = false,
) {
  await page.waitForFunction(() =>
    (
      window as unknown as {
        timingAudio: { src: string; paused: boolean }[];
      }
    ).timingAudio.some((audio) => audio.src && !audio.paused),
  );
  await page.evaluate(
    ([at, eof]) => {
      const elements = (
        window as unknown as {
          timingAudio: {
            currentTime: number;
            ended: boolean;
            paused: boolean;
            src: string;
          }[];
        }
      ).timingAudio;
      for (const element of elements) {
        if (element.src) {
          element.currentTime = at;
          element.ended = eof;
        }
      }
    },
    [seconds, ended] as const,
  );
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
      page.evaluate(() =>
        (
          window as unknown as {
            timingAudio: {
              src: string;
              currentTime: number;
              paused: boolean;
            }[];
          }
        ).timingAudio
          .filter((audio) => audio.src)
          .map(({ currentTime, paused }) => ({ currentTime, paused })),
      );
    await expect(player.getByRole('combobox', { name: 'Track' })).toHaveValue(
      'both',
    );
    await playTurn().click();
    await expect.poll(activeTracks).toEqual([
      { currentTime: 10, paused: false },
      { currentTime: 10, paused: false },
    ]);
    expect(await audioCalls(page)).toEqual([
      { id: expect.any(String), part: 0, track: 'microphone' },
      { id: expect.any(String), part: 0, track: 'call' },
    ]);
    await positionControlledAudio(page, 21.6);
    await expect(player).toContainText('0:21 / 1:00');
    await expect(pauseTurn()).toHaveAttribute('aria-pressed', 'true');
    await expect(turn).toHaveClass(/is-playing/);

    // Activation adds segment padding: resolve each locator afresh so ordinary
    // pointer hit-testing covers the changed layout, including narrow wrapping.
    await pauseTurn().click();
    await expect(
      player.getByRole('button', { name: 'Play', exact: true }),
    ).toBeVisible();
    await expect.poll(activeTracks).toEqual([
      { currentTime: 21.6, paused: true },
      { currentTime: 21.6, paused: true },
    ]);
    await playTurn().click();
    await expect.poll(activeTracks).toEqual([
      { currentTime: 10, paused: false },
      { currentTime: 10, paused: false },
    ]);
    await positionControlledAudio(page, 28.1);
    await expect(
      player.getByRole('button', { name: 'Play', exact: true }),
    ).toBeVisible();
    await expect(player).toContainText('0:28 / 1:00');
    await expect(turn).not.toHaveClass(/is-playing/);
    await expect(playTurn()).toHaveAttribute('aria-pressed', 'false');
    await expect
      .poll(async () => (await activeTracks()).map(({ paused }) => paused))
      .toEqual([true, true]);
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
  await installControlledAudio(page);
  await open(page, true, timingMeeting, timingParts, 'keyboard');
  await page
    .getByRole('button', { name: 'Play 0:10–0:28', exact: true })
    .press('Enter');
  await positionControlledAudio(page, 23, true);
  const player = page.getByRole('region', { name: 'Audio' });
  await expect(
    player.getByRole('button', { name: 'Play', exact: true }),
  ).toBeVisible();
  await expect(player).toContainText('0:23 / 1:00');
  await expect(player.getByRole('alert')).toContainText(
    'ended before the replay boundary',
  );
  expect(
    await page.evaluate(() =>
      (
        window as unknown as {
          timingAudio: { paused: boolean }[];
        }
      ).timingAudio.every((audio) => audio.paused),
    ),
  ).toBe(true);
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
