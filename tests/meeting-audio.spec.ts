import { readFileSync } from 'node:fs';
import { join } from 'node:path';
import AxeBuilder from '@axe-core/playwright';
import { expect, test, type Page } from '@playwright/test';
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
    { atMs: 730_000, label: 'you', text: 'Back after the break.' },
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
  await page.getByRole('button', { name: 'Meetings', exact: true }).click();
  await page
    .getByRole('list', { name: 'Meetings' })
    .getByRole('button', {
      name: new RegExp(`^${customMeeting.title}`),
    })
    .click();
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
  await transcript.getByRole('button', { name: 'Play 12:10' }).click();
  const player = page.getByRole('region', { name: 'Audio' });
  await expect(player.getByRole('button', { name: 'Pause' })).toBeVisible();
  await expect(player.getByRole('alert')).toHaveCount(0);
  await expect(player).toContainText('12:10 / 15:00');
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
