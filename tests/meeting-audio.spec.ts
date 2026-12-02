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

async function open(page: Page, withAudio: boolean) {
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
    [meeting, withAudio ? parts : null] as const,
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
    .getByRole('button', { name: /^Fictional allotment sync/ })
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
  await expect(player).toContainText('Kept only on this Mac.');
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
  await transcript.getByRole('button', { name: 'Play from 12:10' }).click();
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
  await expect(page.getByRole('button', { name: /^Play from/ })).toHaveCount(0);
  expect(await audioCalls(page)).toEqual([]);
});
