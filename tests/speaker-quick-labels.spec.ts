// One-click speaker quick-label chips in Transcripts. Fictional meetings and
// companies only (Northwind, Harbor Studio, Solstice); no real calls or names.
import AxeBuilder from '@axe-core/playwright';
import { expect, test, type Page } from '@playwright/test';
import { speakerQuickLabels } from '../src/lib/speakerQuickLabels';
import type {} from './fixtures/native-microphone';
import type {} from './fixtures/native-meeting-history';

async function openNative(page: Page) {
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
  await page.goto('/?live&keys=set');
}

test('speakerQuickLabels extracts party chips conservatively and always appends Teammate and External', () => {
  expect(speakerQuickLabels('Harbor / Northwind sync')).toEqual([
    'Harbor',
    'Northwind',
    'Teammate',
    'External',
  ]);
  expect(speakerQuickLabels('Harbor <> Northwind')).toEqual([
    'Harbor',
    'Northwind',
    'Teammate',
    'External',
  ]);
  expect(speakerQuickLabels('Harbor x Northwind')).toEqual([
    'Harbor',
    'Northwind',
    'Teammate',
    'External',
  ]);
  expect(speakerQuickLabels('Call with Northwind')).toEqual([
    'Northwind',
    'Teammate',
    'External',
  ]);
  expect(speakerQuickLabels('Northwind — Q4 launch')).toEqual([
    'Northwind',
    'Teammate',
    'External',
  ]);
  expect(speakerQuickLabels('Northwind: Design review')).toEqual([
    'Northwind',
    'Teammate',
    'External',
  ]);

  // Generic, timestamped, noisy, or overly long titles produce only generics.
  expect(speakerQuickLabels('Meeting, 2 Dec 2026, 07:17 UTC')).toEqual([
    'Teammate',
    'External',
  ]);
  expect(speakerQuickLabels('Weekly standup')).toEqual([
    'Teammate',
    'External',
  ]);
  expect(speakerQuickLabels('')).toEqual(['Teammate', 'External']);
  expect(speakerQuickLabels(null)).toEqual(['Teammate', 'External']);
  expect(speakerQuickLabels('https://example.invalid / sync')).toEqual([
    'Teammate',
    'External',
  ]);
  expect(
    speakerQuickLabels(
      'Weekly sync with Very Long Fictional Enterprise Holdings Group',
    ),
  ).toEqual(['Teammate', 'External']);

  // Deduplicates case-insensitively and omits whichever label is already active.
  expect(speakerQuickLabels('Northwind / Northwind call')).toEqual([
    'Northwind',
    'Teammate',
    'External',
  ]);
  expect(speakerQuickLabels('Harbor / Northwind sync', 'Northwind')).toEqual([
    'Harbor',
    'Teammate',
    'External',
  ]);
  expect(speakerQuickLabels('Harbor / Northwind sync', 'Teammate')).toEqual([
    'Harbor',
    'Northwind',
    'External',
  ]);
  expect(speakerQuickLabels('Harbor / Northwind sync', 'External')).toEqual([
    'Harbor',
    'Northwind',
    'Teammate',
  ]);
});

test('clicking quick-label chips renames diarized speakers in one click and restores focus cleanly', async ({
  page,
}) => {
  await openNative(page);
  await page.evaluate(() => {
    window.historyTest.add({
      title: 'Harbor Studio / Northwind sync',
      startedAtMs: Date.UTC(2026, 10, 30, 10),
      durationMs: 600_000,
      sources: 'both',
      transcript: [
        {
          atMs: 1_000,
          label: 'them',
          speakerId: 0,
          text: 'Fictional opening from the first speaker.',
        },
        {
          atMs: 2_500,
          label: 'them',
          speakerId: 1,
          text: 'Fictional point from the second speaker.',
        },
        {
          atMs: 4_000,
          label: 'them',
          speakerId: 0,
          text: 'Follow-up from the first speaker.',
        },
      ],
      notes: '',
      cues: [],
    });
    window.historyTest.add({
      title: 'Meeting, 2 Dec 2026, 07:17 UTC',
      startedAtMs: Date.UTC(2026, 10, 29, 7, 17),
      durationMs: 300_000,
      sources: 'both',
      transcript: [
        {
          atMs: 1_000,
          label: 'them',
          speakerId: 0,
          text: 'Fictional untitled meeting line.',
        },
      ],
      notes: '',
      cues: [],
    });
  });

  await page.getByRole('button', { name: 'Meetings', exact: true }).click();
  await page
    .getByRole('button', { name: /^Harbor Studio \/ Northwind sync/ })
    .click();

  const transcript = page
    .getByRole('region', { name: /Transcript \(3\)/ })
    .locator('.transcript');
  await expect(transcript.locator('.transcript-speaker-chip')).toHaveText([
    'Speaker 1',
    'Speaker 2',
    'Speaker 1',
  ]);

  // Open Speaker 1 editor and verify all 4 quick-label chips are offered.
  await transcript
    .getByRole('button', { name: 'Rename Speaker 1' })
    .first()
    .click();
  const quickGroup = transcript.getByRole('group', {
    name: 'Quick speaker labels',
  });
  await expect(quickGroup.getByRole('button')).toHaveText([
    'Harbor Studio',
    'Northwind',
    'Teammate',
    'External',
  ]);

  // Accessibility check while quick-label editor is open.
  const axe = await new AxeBuilder({ page })
    .include('.transcript')
    .withTags(['wcag2a', 'wcag2aa', 'wcag21aa', 'wcag22aa'])
    .disableRules(['color-contrast'])
    .analyze();
  expect(axe.violations).toEqual([]);

  // Clicking "Northwind" saves in one click, updates only Speaker 1 lines,
  // never auto-stamps Speaker 2, and restores focus to the updated chip.
  await quickGroup.getByRole('button', { name: 'Northwind' }).click();
  await expect(transcript.locator('.transcript-speaker-chip')).toHaveText([
    'Northwind',
    'Speaker 2',
    'Northwind',
  ]);
  await expect(
    transcript.getByRole('button', { name: 'Rename Northwind' }).first(),
  ).toBeFocused();

  // Reopening skips "Northwind" and Escape restores chip focus.
  await transcript
    .getByRole('button', { name: 'Rename Northwind' })
    .first()
    .click();
  await expect(quickGroup.getByRole('button')).toHaveText([
    'Harbor Studio',
    'Teammate',
    'External',
  ]);
  await expect(
    transcript.getByRole('textbox', { name: 'Speaker 1 name', exact: true }),
  ).toBeFocused();
  await page.keyboard.press('Escape');
  await expect(
    transcript.getByRole('button', { name: 'Rename Northwind' }).first(),
  ).toBeFocused();

  // Quick-labeling Speaker 2 as "Teammate" keeps Northwind untouched.
  await transcript.getByRole('button', { name: 'Rename Speaker 2' }).click();
  await quickGroup.getByRole('button', { name: 'Teammate' }).click();
  await expect(transcript.locator('.transcript-speaker-chip')).toHaveText([
    'Northwind',
    'Teammate',
    'Northwind',
  ]);

  // Timestamped generic title omits spurious party chips and offers Teammate / External.
  await page.getByRole('button', { name: 'Back to meetings' }).click();
  await page
    .getByRole('button', { name: /^Meeting, 2 Dec 2026, 07:17 UTC/ })
    .click();
  await page.getByRole('button', { name: 'Rename Speaker 1' }).click();
  await expect(
    page
      .getByRole('group', { name: 'Quick speaker labels' })
      .getByRole('button'),
  ).toHaveText(['Teammate', 'External']);
});
