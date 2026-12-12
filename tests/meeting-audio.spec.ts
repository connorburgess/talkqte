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

// The player's 20 ms dead band, as the controlled-audio tests check it. The
// fake's positions are sums of 1 ms clock steps times rates, so a gap the
// player accepted at exactly 20 ms can read back a few float ulps over it;
// a nanosecond covers that rounding and nothing a listener could hear.
const IN_STEP_S = 0.02 + 1e-9;

// Louder than this counts as heard. The player waits 80 dB down (0.0001)
// rather than at 0, so that Chromium keeps one output clock throughout; 0.001
// (60 dB down) is still far below the fade's first audible step, 0.25.
const HEARD_ABOVE = 0.001;

// Deterministic software transport only: no codec/device/acoustic acceptance.
// With `running`, a playing element's position advances with the page clock
// at its playbackRate (unless `stalled`), and every position write by the
// player is logged in `seeks`; `shift` moves it without counting as a seek.
async function installControlledAudio(page: Page, running = false) {
  await page.addInitScript((runs) => {
    const instances: ControlledAudio[] = [];
    // A real element's currentTime moves only between tasks, so every read
    // in one task agrees. WebKit's page clock moves in 1 ms steps, and two
    // separate reads can land a step apart: the player's gate, the tests and
    // each rebase would then see two tracks at different instants. The fake
    // reads the clock once per task and holds it until the microtasks run.
    let held: number | null = null;
    const clock = () => {
      if (held === null) {
        held = performance.now();
        queueMicrotask(() => {
          held = null;
        });
      }
      return held;
    };
    class ControlledAudio {
      base = 0;
      since = clock();
      rate = 1;
      stall = false;
      seeks: number[] = [];
      rates: number[] = [];
      ended = false;
      paused = true;
      src = '';
      preload = '';
      // Always ready and never seeking, so the player's readiness wait
      // passes at once; the timing tests drive position by hand.
      readyState = 4;
      seeking = false;
      error = null;
      mute = false;
      level = 1;
      constructor() {
        instances.push(this);
      }
      get muted() {
        return this.mute;
      }
      set muted(mute: boolean) {
        this.loudness(mute, this.level);
      }
      get volume() {
        return this.level;
      }
      set volume(level: number) {
        this.loudness(this.mute, level);
      }
      // A test can make a playing element's clock fall behind when it goes
      // from volume 0 or muted to audible, as Chromium's does when it moves
      // the element from its stand-in output to the real one.
      loudness(mute: boolean, level: number) {
        const was = !this.mute && this.level > 0;
        this.mute = mute;
        this.level = level;
        if (was || mute || level === 0 || this.paused) return;
        const lag =
          (window as unknown as { wakeLag?: number[] }).wakeLag?.[
            instances.filter(({ src }) => src).indexOf(this)
          ] ?? 0;
        this.hold(-lag);
      }
      get currentTime() {
        return this.positionAt(clock());
      }
      positionAt(now: number) {
        const moving = runs && !this.paused && !this.stall;
        return (
          this.base + (moving ? ((now - this.since) / 1000) * this.rate : 0)
        );
      }
      set currentTime(at: number) {
        this.seeks.push(at);
        this.rebase(at);
      }
      get playbackRate() {
        return this.rate;
      }
      set playbackRate(rate: number) {
        this.hold();
        this.rate = rate;
        this.rates.push(rate);
      }
      get stalled() {
        return this.stall;
      }
      set stalled(stall: boolean) {
        this.hold();
        this.stall = stall;
      }
      rebase(at: number, now = clock()) {
        this.base = at;
        this.since = now;
      }
      // Rebase at the current position, before a rate or stall change, as
      // a real element keeps its position when its rate changes.
      hold(by = 0) {
        const now = clock();
        this.rebase(this.positionAt(now) + by, now);
      }
      shift(by: number) {
        this.hold(by);
      }
      addEventListener() {}
      removeEventListener() {}
      load() {}
      play() {
        // A test can make the Nth play() start its clock behind, as a real
        // element's audio output can start after its sibling's.
        const lag =
          (window as unknown as { playLag?: number[] }).playLag?.shift() ?? 0;
        this.hold(-lag);
        this.paused = false;
        return Promise.resolve();
      }
      pause() {
        this.hold();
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
  }, running);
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
    await expect(pauseTurn()).not.toHaveAttribute('aria-pressed');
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
    await expect(playTurn()).not.toHaveAttribute('aria-pressed');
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

// "Both" keeps the call track in step with the microphone track by nudging
// its rate. Controlled Audio on the page clock: transport logic only, no
// codec, device or audible alignment.
interface Follower {
  lead: number;
  follower: number;
  leadRate: number;
  rate: number;
  seeks: number;
  rates: number[];
}

const syncState = (page: Page): Promise<Follower> =>
  page.evaluate(() => {
    const [lead, follower] = (
      window as unknown as {
        timingAudio: {
          src: string;
          currentTime: number;
          playbackRate: number;
          seeks: number[];
          rates: number[];
        }[];
      }
    ).timingAudio.filter((audio) => audio.src);
    return {
      lead: lead!.currentTime,
      follower: follower!.currentTime,
      leadRate: lead!.playbackRate,
      rate: follower!.playbackRate,
      seeks: follower!.seeks.length,
      rates: [...follower!.rates],
    };
  });

const onFollower = (page: Page, change: 'shift' | 'stall' | 'resume') =>
  page.evaluate((what) => {
    const follower = (
      window as unknown as {
        timingAudio: {
          src: string;
          stalled: boolean;
          shift(by: number): void;
        }[];
      }
    ).timingAudio.filter((audio) => audio.src)[1]!;
    if (what === 'shift') follower.shift(-0.12);
    else follower.stalled = what === 'stall';
  }, change);

const gapOf = (state: Follower) => Math.abs(state.follower - state.lead);

async function openBoth(page: Page) {
  await installControlledAudio(page, true);
  await open(page, true, timingMeeting, [
    {
      part: 0,
      offsetMs: 0,
      tracks: [
        { track: 'microphone', durationMs: 60_000 },
        { track: 'call', durationMs: 60_000 },
      ],
    },
  ]);
  const player = page.getByRole('region', { name: 'Audio' });
  await player.getByRole('button', { name: 'Play', exact: true }).click();
  await expect(
    player.getByRole('button', { name: 'Pause', exact: true }),
  ).toBeVisible();
  // The start gate has finished: both tracks are heard, so what follows
  // is the ordinary in-play nudge, not the gate.
  await expect
    .poll(() =>
      page.evaluate(() =>
        (
          window as unknown as {
            timingAudio: { src: string; muted: boolean; volume: number }[];
          }
        ).timingAudio
          .filter((audio) => audio.src)
          .every((audio) => !audio.muted && audio.volume === 1),
      ),
    )
    .toBe(true);
  return player;
}

test('both tracks stay in step by nudging the follower’s rate, without re-seeking it', async ({
  page,
}) => {
  const player = await openBoth(page);
  const start = await syncState(page);

  // The follower falls 120 ms behind: it speeds up, never re-seeks, and
  // comes back to exactly rate 1 once within 20 ms.
  await onFollower(page, 'shift');
  await expect
    .poll(async () => (await syncState(page)).rate, { timeout: 2_000 })
    .toBeGreaterThan(1);
  await expect
    .poll(
      async () => {
        const state = await syncState(page);
        return gapOf(state) <= IN_STEP_S && state.rate === 1;
      },
      { timeout: 6_000 },
    )
    .toBe(true);
  const settled = await syncState(page);
  expect(settled.seeks).toBe(start.seeks);
  expect(settled.leadRate).toBe(1);
  for (const rate of settled.rates) {
    expect(rate).toBeGreaterThanOrEqual(0.95);
    expect(rate).toBeLessThanOrEqual(1.05);
  }

  // Steady play: no re-seeks, rate stays 1, gap stays within 20 ms.
  await page.waitForTimeout(1_500);
  const steady = await syncState(page);
  expect(steady.seeks).toBe(start.seeks);
  expect(steady.rate).toBe(1);
  expect(gapOf(steady)).toBeLessThanOrEqual(IN_STEP_S);

  // A nudge does not survive Pause, or the next start.
  await onFollower(page, 'shift');
  await expect
    .poll(async () => (await syncState(page)).rate, { timeout: 2_000 })
    .toBeGreaterThan(1);
  await player.getByRole('button', { name: 'Pause', exact: true }).click();
  await expect(
    player.getByRole('button', { name: 'Play', exact: true }),
  ).toBeVisible();
  expect((await syncState(page)).rate).toBe(1);
  await player.getByRole('button', { name: 'Play', exact: true }).click();
  await expect(
    player.getByRole('button', { name: 'Pause', exact: true }),
  ).toBeVisible();
  const restarted = await syncState(page);
  expect(restarted.rate).toBe(1);
  expect(restarted.leadRate).toBe(1);

  // Nor a Track switch: the single track plays at rate 1.
  await onFollower(page, 'shift');
  await expect
    .poll(async () => (await syncState(page)).rate, { timeout: 2_000 })
    .toBeGreaterThan(1);
  await player.getByRole('combobox', { name: 'Track' }).selectOption('call');
  await expect
    .poll(() =>
      page.evaluate(() =>
        (
          window as unknown as {
            timingAudio: { playbackRate: number }[];
          }
        ).timingAudio.every(({ playbackRate }) => playbackRate === 1),
      ),
    )
    .toBe(true);
});

test('a real stall in both tracks re-seeks the follower exactly once', async ({
  page,
}) => {
  await openBoth(page);
  const start = await syncState(page);
  await onFollower(page, 'stall');
  await page.waitForTimeout(700);
  await onFollower(page, 'resume');
  await page.waitForTimeout(1_500);
  const after = await syncState(page);
  expect(after.seeks - start.seeks).toBe(1);
  expect(after.leadRate).toBe(1);
  await expect
    .poll(async () => gapOf(await syncState(page)), { timeout: 4_000 })
    .toBeLessThanOrEqual(IN_STEP_S);
  expect((await syncState(page)).seeks - start.seeks).toBe(1);
});

// Real Chromium media elements on the generated tone in both tracks. Both
// play() calls run in one task, but each element's audio output starts on
// its own, so on a loaded runner the clocks can begin tens of ms apart (CI
// saw 30 ms growing to 80 ms). Heard together that is the echo of the first
// click, so "Both" stays unheard until the tracks are within 20 ms: from the
// first audible moment they are within 20 ms with no follower seek, and
// nothing is heard from both while they are further apart. This is the
// element clock only, not the device output; WebKit is left to the
// Controlled Audio cases because CI's WebKitGTK may treat a rate change as a
// seek. A Mac starts both clocks together, so the second case starts the
// second track 80 ms late on purpose: the gate then really pulls it in, and a
// real element applies that rate change about 100 ms late, which a gate that
// opened on one reading inside 20 ms let be heard at 20 to 40 ms apart.
for (const lagMs of [0, 80]) {
  test(`real media elements play both tracks within 20 ms of each other without re-seeking${lagMs ? `, the second started ${lagMs} ms late` : ''}`, async ({
    page,
    browserName,
  }) => {
    test.skip(browserName !== 'chromium', 'Chromium element clock only');
    await page.addInitScript((lag) => {
      if (lag) {
        // The second play() in a task starts lag ms later, in its own task.
        const play = HTMLMediaElement.prototype.play;
        let earlier = false;
        HTMLMediaElement.prototype.play = function (this: HTMLMediaElement) {
          if (!earlier) {
            earlier = true;
            setTimeout(() => (earlier = false), 0);
            return play.call(this);
          }
          return new Promise<void>((resolve, reject) =>
            setTimeout(() => play.call(this).then(resolve, reject), lag),
          );
        };
      }
      const made: HTMLAudioElement[] = [];
      const seeks = new Map<HTMLAudioElement, number>();
      const Real = window.Audio;
      window.Audio = function () {
        const element = new Real();
        made.push(element);
        seeks.set(element, 0);
        element.addEventListener('seeking', () =>
          seeks.set(element, seeks.get(element)! + 1),
        );
        return element;
      } as unknown as typeof Audio;
      (window as unknown as { realAudio: unknown }).realAudio = { made, seeks };
    }, lagMs);
    await open(page, true, timingMeeting, [
      {
        part: 0,
        offsetMs: 0,
        tracks: [
          { track: 'microphone', durationMs: 5_000 },
          { track: 'call', durationMs: 5_000 },
        ],
      },
    ]);
    const player = page.getByRole('region', { name: 'Audio' });
    await player.getByRole('button', { name: 'Play', exact: true }).click();
    await expect(
      player.getByRole('button', { name: 'Pause', exact: true }),
    ).toBeVisible();
    const sample = () =>
      page.evaluate((heardAbove) => {
        const { made, seeks } = (
          window as unknown as {
            realAudio: {
              made: HTMLAudioElement[];
              seeks: Map<HTMLAudioElement, number>;
            };
          }
        ).realAudio;
        const [lead, follower] = made.filter(
          (element) => element.src && !element.paused,
        );
        if (!lead || !follower) return null;
        const heard = (element: HTMLAudioElement) =>
          !element.muted && element.volume > heardAbove;
        return {
          gap: Math.abs(follower.currentTime - lead.currentTime),
          seeks: seeks.get(follower)!,
          rate: follower.playbackRate,
          both: heard(lead) && heard(follower),
          heard: heard(lead) || heard(follower),
        };
      }, HEARD_ABOVE);
    await expect.poll(sample).not.toBeNull();
    const first = (await sample())!;
    // Until both are heard: never both while apart, and no seek.
    const before: { gap: number; both: boolean; seeks: number }[] = [];
    await expect
      .poll(
        async () => {
          const now = await sample();
          if (!now) return 'not playing';
          before.push(now);
          return now.both ? 'heard' : 'silent';
        },
        { intervals: [10] },
      )
      .toBe('heard');
    for (const now of before) {
      if (now.both) expect(now.gap).toBeLessThanOrEqual(0.02);
      expect(now.seeks).toBe(first.seeks);
    }
    // From the first audible moment: within 20 ms, no seek, a gentle rate.
    let worst = 0;
    let samples = 0;
    for (let i = 0; i < 25; i++) {
      await page.waitForTimeout(100);
      const now = await sample();
      if (!now) break;
      samples += 1;
      expect(now.both).toBe(true);
      worst = Math.max(worst, now.gap);
      expect(now.seeks).toBe(first.seeks);
      expect(now.rate).toBeGreaterThanOrEqual(0.95);
      expect(now.rate).toBeLessThanOrEqual(1.05);
    }
    // The tone is about five seconds long; most of the window is sampled.
    expect(samples).toBeGreaterThanOrEqual(15);
    expect(worst).toBeLessThanOrEqual(0.02);
  });
}

// The second case is CI run 48967670151: the gate held the tracks within 2 ms,
// then the follower's clock fell 27 ms behind as it became audible, because
// the gate had muted it. Waiting at a volume above 0 leaves the clock alone.
for (const { name, wakeLag } of [
  { name: '', wakeLag: [0, 0] },
  {
    name: ', in a webview whose clock steps when a muted track is heard',
    wakeLag: [0, 0.027],
  },
])
  test(`both tracks stay silent while the call track starts 80 ms behind, then are heard together${name}`, async ({
    page,
  }) => {
    await installControlledAudio(page, true);
    await page.addInitScript((wake) => {
      const w = window as unknown as { playLag: number[]; wakeLag: number[] };
      w.playLag = [0, 0.08];
      w.wakeLag = wake;
    }, wakeLag);
    await open(page, true, timingMeeting, [
      {
        part: 0,
        offsetMs: 0,
        tracks: [
          { track: 'microphone', durationMs: 60_000 },
          { track: 'call', durationMs: 60_000 },
        ],
      },
    ]);
    const player = page.getByRole('region', { name: 'Audio' });
    await player.getByRole('button', { name: 'Play', exact: true }).click();
    const read = () =>
      page.evaluate((heardAbove) => {
        const [lead, follower] = (
          window as unknown as {
            timingAudio: {
              src: string;
              paused: boolean;
              currentTime: number;
              muted: boolean;
              volume: number;
              seeks: number[];
              playbackRate: number;
            }[];
          }
        ).timingAudio.filter((audio) => audio.src && !audio.paused);
        if (!lead || !follower) return null;
        const heard = (element: { muted: boolean; volume: number }) =>
          !element.muted && element.volume > heardAbove;
        return {
          gap: Math.abs(follower.currentTime - lead.currentTime),
          lead: heard(lead),
          follower: heard(follower),
          seeks: follower.seeks.length,
          rate: follower.playbackRate,
        };
      }, HEARD_ABOVE);
    await expect.poll(read).not.toBeNull();
    const first = (await read())!;
    // The lag is really there at the start, so the gate had work to do.
    expect(first.gap).toBeGreaterThan(0.02);
    const seen: NonNullable<Awaited<ReturnType<typeof read>>>[] = [];
    await expect
      .poll(
        async () => {
          const now = (await read())!;
          seen.push(now);
          return now.lead && now.follower;
        },
        { intervals: [10] },
      )
      .toBe(true);
    for (const now of seen) {
      // Nothing is heard before both are, and both only when in step.
      expect(now.lead).toBe(now.follower);
      if (now.lead) expect(now.gap).toBeLessThanOrEqual(IN_STEP_S);
      expect(now.seeks).toBe(first.seeks);
    }
    // Heard together, they stay in step at the ordinary gentle rate.
    await page.waitForTimeout(500);
    const steady = (await read())!;
    expect(steady.lead && steady.follower).toBe(true);
    expect(steady.gap).toBeLessThanOrEqual(IN_STEP_S);
    expect(steady.seeks).toBe(first.seeks);
    expect(steady.rate).toBeGreaterThanOrEqual(0.95);
    expect(steady.rate).toBeLessThanOrEqual(1.05);
  });
