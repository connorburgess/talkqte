// Manual "same person" speaker merge in Meetings and the live transcript.
// Fictional meetings and names only (Northwind orchard); no real calls.
import AxeBuilder from '@axe-core/playwright';
import { expect, test, type Page } from '@playwright/test';
import { speakerMergeOptions, speakerLabel } from '../src/lib/speakerMerges';
import type {} from './fixtures/native-microphone';
import type {} from './fixtures/native-meeting-history';

async function openNative(page: Page, search = '/?live&keys=set') {
  await page.emulateMedia({ reducedMotion: 'reduce' });
  await page.route('**/*', async (route) => {
    if (route.request().resourceType() !== 'document') return route.continue();
    const response = await route.fetch();
    await route.fulfill({
      response,
      body: (await response.text()).replace(
        '/src/main.tsx',
        '/tests/fixtures/native-microphone.ts',
      ),
    });
  });
  await page.goto(search);
}

const fictionalLines = [
  { atMs: 1_000, speakerId: 0, text: 'Fictional orchard opening.' },
  { atMs: 2_500, speakerId: 1, text: 'A different fictional voice.' },
  { atMs: 4_000, speakerId: 2, text: 'The first voice, numbered again.' },
  { atMs: 5_500, speakerId: 1, text: 'The different voice replies.' },
];

function addMeeting(page: Page, speakerMerges?: Record<number, number>) {
  return page.evaluate(
    ({ lines, merges }) => {
      window.historyTest.add({
        title: 'Northwind orchard review',
        startedAtMs: Date.UTC(2026, 10, 30, 10),
        durationMs: 600_000,
        sources: 'both',
        transcript: lines.map((line) => ({ ...line, label: 'them' as const })),
        speakerNames: { 1: 'Avery' },
        speakerMerges: merges,
        notes: '',
        cues: [],
      });
    },
    { lines: fictionalLines, merges: speakerMerges },
  );
}

async function openMeeting(page: Page) {
  await page.getByRole('button', { name: 'Meetings', exact: true }).click();
  await page.getByRole('button', { name: /^Northwind orchard review/ }).click();
  return page
    .getByRole('region', { name: /Transcript \(4\)/ })
    .locator('.transcript');
}

test('speakerMergeOptions offers unjoined speakers and lists those already joined', () => {
  const names = { 1: 'Avery' };
  expect(speakerLabel(2, names, { 2: 0 })).toBe('Speaker 1');
  expect(speakerLabel(0, names, { 0: 1 })).toBe('Avery');
  expect(speakerMergeOptions(2, [0, 1, 2, 1], names, undefined)).toEqual({
    targets: [
      { speakerId: 0, label: 'Speaker 1' },
      { speakerId: 1, label: 'Avery' },
    ],
    joined: [],
  });
  expect(speakerMergeOptions(0, [0, 1, 2], names, { 2: 0 })).toEqual({
    targets: [{ speakerId: 1, label: 'Avery' }],
    joined: [{ speakerId: 2, label: 'Speaker 3' }],
  });
});

test('a saved meeting joins two speakers on every line, keeps it when reopened, and splits them again', async ({
  page,
}) => {
  await openNative(page);
  await addMeeting(page);
  let transcript = await openMeeting(page);
  await expect(transcript.locator('.transcript-speaker-chip')).toHaveText([
    'Speaker 1',
    'Avery',
    'Speaker 3',
    'Avery',
  ]);

  await transcript.getByRole('button', { name: 'Rename Speaker 3' }).click();
  const sameAs = transcript.getByRole('group', { name: 'Same person as' });
  await expect(sameAs.getByRole('button')).toHaveText(['Speaker 1', 'Avery']);
  const axe = await new AxeBuilder({ page })
    .include('.transcript')
    .withTags(['wcag2a', 'wcag2aa', 'wcag21aa', 'wcag22aa'])
    .disableRules(['color-contrast'])
    .analyze();
  expect(axe.violations).toEqual([]);
  await sameAs
    .getByRole('button', { name: 'Same person as Speaker 1' })
    .click();

  await expect(transcript.locator('.transcript-speaker-chip')).toHaveText([
    'Speaker 1',
    'Avery',
    'Speaker 1',
    'Avery',
  ]);
  await expect(
    page.getByText(/Speaker 3 now shows as “Speaker 1”/),
  ).toBeVisible();
  const merged = await page.evaluate(() =>
    window.historyTest.calls
      .filter((call) => call.command === 'merge_kept_meeting_speaker')
      .map((call) => call.args),
  );
  expect(merged).toEqual([
    { id: expect.any(String), speakerId: 2, intoSpeakerId: 0 },
  ]);

  // Renaming the joined speaker names both voices' lines.
  await transcript
    .getByRole('button', { name: 'Rename Speaker 1' })
    .first()
    .click();
  await transcript
    .getByRole('textbox', { name: 'Speaker 1 name' })
    .fill('Rowan');
  await transcript.getByRole('button', { name: 'Save' }).click();
  await expect(transcript.locator('.transcript-speaker-chip')).toHaveText([
    'Rowan',
    'Avery',
    'Rowan',
    'Avery',
  ]);

  // Leaving and reopening the meeting reads the stored merge back.
  await page.getByRole('button', { name: 'Back to meetings' }).click();
  await page.getByRole('button', { name: /^Northwind orchard review/ }).click();
  transcript = page
    .getByRole('region', { name: /Transcript \(4\)/ })
    .locator('.transcript');
  await expect(transcript.locator('.transcript-speaker-chip')).toHaveText([
    'Rowan',
    'Avery',
    'Rowan',
    'Avery',
  ]);

  // Undo: split Speaker 3 back out from the joined speaker's editor.
  await transcript
    .getByRole('button', { name: 'Rename Rowan' })
    .first()
    .click();
  await transcript
    .getByRole('group', { name: 'Joined speakers' })
    .getByRole('button', { name: 'Split Speaker 3' })
    .click();
  await expect(transcript.locator('.transcript-speaker-chip')).toHaveText([
    'Rowan',
    'Avery',
    'Speaker 3',
    'Avery',
  ]);
});

test('a meeting stored with a merge opens with the joined label after a reload', async ({
  page,
}) => {
  await openNative(page);
  await page.reload();
  // The stand-in history lives in memory, so after the reload it is given
  // the meeting as the stored file reads back (the Rust store test covers
  // writing and reopening the file).
  await addMeeting(page, { 2: 0 });
  const transcript = await openMeeting(page);
  await expect(transcript.locator('.transcript-speaker-chip')).toHaveText([
    'Speaker 1',
    'Avery',
    'Speaker 1',
    'Avery',
  ]);
});

test('the live transcript joins two speakers and splits them again without changing lines', async ({
  page,
}) => {
  await openNative(page, '/?keys=set');
  await page.evaluate(async () => {
    await window.liveTest.start();
    await window.liveTest.publish({
      sources: {
        microphone: true,
        application: 'Fictional Call',
        applicationAttached: true,
      },
      transcript: [
        {
          id: 'a',
          speaker: 'Speaker 1',
          speakerId: 0,
          atMs: 10_000,
          text: 'Fictional orchard opening.',
        },
        {
          id: 'b',
          speaker: 'Speaker 2',
          speakerId: 1,
          atMs: 12_000,
          text: 'A different fictional voice.',
        },
        {
          id: 'c',
          speaker: 'Speaker 3',
          speakerId: 2,
          atMs: 14_000,
          text: 'The first voice, numbered again.',
        },
      ],
    });
  });
  await page.getByRole('tab', { name: /Transcript/ }).click();
  const chips = page.locator('.transcript .transcript-speaker-chip');
  await expect(chips).toHaveText(['Speaker 1', 'Speaker 2', 'Speaker 3']);

  await page.getByRole('button', { name: 'Rename Speaker 3' }).click();
  await page
    .getByRole('group', { name: 'Same person as' })
    .getByRole('button', { name: 'Same person as Speaker 1' })
    .click();
  await expect(chips).toHaveText(['Speaker 1', 'Speaker 2', 'Speaker 1']);
  const after = await page.evaluate(() => window.liveTest.session());
  expect(after.speakerMerges).toEqual({ 2: 0 });
  // Lines keep their own speaker and label; only the view joins them.
  expect(after.transcript.map((s) => [s.speakerId, s.speaker])).toEqual([
    [0, 'Speaker 1'],
    [1, 'Speaker 2'],
    [2, 'Speaker 3'],
  ]);

  await page.getByRole('button', { name: 'Rename Speaker 1' }).first().click();
  await page
    .getByRole('group', { name: 'Joined speakers' })
    .getByRole('button', { name: 'Split Speaker 3' })
    .click();
  await expect(chips).toHaveText(['Speaker 1', 'Speaker 2', 'Speaker 3']);
  expect(
    (await page.evaluate(() => window.liveTest.session())).speakerMerges,
  ).toBeUndefined();
});
