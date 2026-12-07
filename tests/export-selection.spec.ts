import { expect, test, type Page } from '@playwright/test';
import type {} from './fixtures/native-microphone';
import type {} from './fixtures/native-meeting-history';

async function openNative(page: Page) {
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
  await page.goto('/');
}

const exportDialog = (page: Page) =>
  page.getByRole('dialog', { name: 'Review your export' });

test('ended-session export lets you choose individual cues and transcript lines', async ({
  page,
}) => {
  await openNative(page);
  await page.evaluate(() =>
    window.liveTest.publish({
      live: true,
      status: 'ended',
      notes: 'Fictional greenhouse handover.',
      speakerNames: { 0: 'Priya' },
      speakerMerges: { 1: 0 },
      transcript: [
        {
          id: 't-1',
          atMs: 5_000,
          speaker: 'Speaker 1',
          speakerId: 0,
          text: 'The fictional south latch needs oil.',
        },
        {
          id: 't-2',
          atMs: 12_000,
          speaker: 'Speaker 2',
          speakerId: 1,
          text: 'I will bring the brass spare key.',
        },
        {
          id: 't-3',
          atMs: 20_000,
          speaker: 'You',
          text: 'Let us meet by the potting bench.',
        },
      ],
      shownCues: [
        {
          atMs: 6_000,
          kind: 'You could ask',
          question: 'Who checks the south latch?',
          evidence: 'The fictional south latch needs oil.',
        },
        {
          atMs: 13_000,
          kind: 'You could ask',
          question: 'When is the brass key arriving?',
          evidence: 'I will bring the brass spare key.',
        },
      ],
      cue: null,
    }),
  );

  await page
    .getByRole('button', { name: 'Export Markdown…', exact: true })
    .click();
  const dialog = exportDialog(page);
  const keep = dialog.getByRole('checkbox', {
    name: 'Include transcript and shown cues',
  });
  await keep.check();

  // Default includes all cues and lines, preserving speaker merges; disclosures start collapsed.
  const pre = dialog.locator('pre');
  await expect(pre).toContainText('Who checks the south latch?');
  await expect(pre).toContainText('When is the brass key arriving?');
  await expect(pre).toContainText(
    '- 0:05 Priya: The fictional south latch needs oil.',
  );
  await expect(pre).toContainText(
    '- 0:12 Priya: I will bring the brass spare key.',
  );
  await expect(pre).toContainText('- 0:20 Let us meet by the potting bench.');

  const cuesSummary = dialog.locator('summary', {
    hasText: 'Choose cues (2 of 2)',
  });
  const linesSummary = dialog.locator('summary', {
    hasText: 'Choose lines (3 of 3)',
  });
  await expect(cuesSummary).toBeVisible();
  await expect(linesSummary).toBeVisible();
  await expect(dialog.locator('details[open]')).toHaveCount(0);

  // Open both disclosures and uncheck one cue and one transcript line.
  await cuesSummary.click();
  await linesSummary.click();
  await dialog
    .getByRole('checkbox', { name: /Who checks the south latch\?/ })
    .uncheck();
  await dialog
    .getByRole('checkbox', { name: /The fictional south latch needs oil\./ })
    .uncheck();

  await expect(
    dialog.locator('summary', { hasText: 'Choose cues (1 of 2)' }),
  ).toBeVisible();
  await expect(
    dialog.locator('summary', { hasText: 'Choose lines (2 of 3)' }),
  ).toBeVisible();
  await expect(pre).not.toContainText('Who checks the south latch?');
  await expect(pre).toContainText('When is the brass key arriving?');
  await expect(pre).not.toContainText('- 0:05 Priya:');
  await expect(pre).toContainText(
    '- 0:12 Priya: I will bring the brass spare key.',
  );
  await expect(pre).toContainText('- 0:20 Let us meet by the potting bench.');

  // Keyboard toggle None and Select all on transcript lines.
  const linesDetails = dialog.locator('details').nth(1);
  const noneBtn = linesDetails.getByRole('button', {
    name: 'None',
    exact: true,
  });
  const allBtn = linesDetails.getByRole('button', {
    name: 'Select all',
    exact: true,
  });
  await noneBtn.focus();
  await page.keyboard.press('Enter');
  await expect(
    dialog.locator('summary', { hasText: 'Choose lines (0 of 3)' }),
  ).toBeVisible();
  await expect(pre).not.toContainText('- 0:12 Priya:');
  await expect(pre).toContainText('## Transcript\n\nNone.');

  await allBtn.focus();
  await page.keyboard.press('Space');
  await expect(
    dialog.locator('summary', { hasText: 'Choose lines (3 of 3)' }),
  ).toBeVisible();
  await expect(pre).toContainText(
    '- 0:05 Priya: The fictional south latch needs oil.',
  );

  // Uncheck the third line again and verify the saved export matches the preview.
  await dialog
    .getByRole('checkbox', { name: /Let us meet by the potting bench\./ })
    .uncheck();
  const expectedPreview = (await pre.textContent()) ?? '';
  expect(expectedPreview).not.toContain('Let us meet by the potting bench.');
  expect(expectedPreview).toContain('When is the brass key arriving?');
  expect(expectedPreview).not.toContain('Who checks the south latch?');

  await dialog
    .getByRole('button', { name: 'Choose destination', exact: true })
    .click();
  await expect(dialog).toHaveCount(0);
  expect(await page.evaluate(() => window.liveTest.exports())).toEqual([
    expectedPreview,
  ]);
});

test('kept-meeting export lets you choose individual cues and transcript lines', async ({
  page,
}) => {
  await openNative(page);
  await page.evaluate(() =>
    window.historyTest.add({
      title: 'Fictional orchard planning',
      startedAtMs: Date.UTC(2026, 10, 8, 9, 30),
      durationMs: 300_000,
      sources: 'both',
      microphone: { backend: 'voiceProcessingIO' },
      notes: 'Order cedar stakes for the south row.',
      speakerNames: { 0: 'Priya' },
      speakerMerges: { 1: 0 },
      cues: [
        {
          atMs: 4_000,
          kind: 'You could ask',
          question: 'Who waters the orchard?',
          evidence: 'Someone should water the orchard.',
        },
        {
          atMs: 9_000,
          kind: 'You could ask',
          question: 'Which Friday is harvest?',
          evidence: 'Harvest is soon.',
        },
      ],
      transcript: [
        {
          atMs: 3_000,
          label: 'them',
          speakerId: 0,
          text: 'Someone should water the orchard.',
        },
        {
          atMs: 8_000,
          label: 'them',
          speakerId: 1,
          text: 'Harvest is soon.',
        },
        {
          atMs: 14_000,
          label: 'you',
          text: 'I can bring the spare watering cans.',
        },
      ],
    }),
  );

  await page.getByRole('button', { name: 'Meetings', exact: true }).click();
  await page
    .locator('button.history-item', { hasText: 'Fictional orchard planning' })
    .click();
  await page
    .getByRole('button', { name: 'Export Markdown…', exact: true })
    .click();

  const dialog = exportDialog(page);
  await expect(dialog).toBeVisible();
  const pre = dialog.locator('pre');

  // Default includes all items, merges Speaker 2 into Priya, and excludes microphone backend.
  await expect(pre).toContainText('Who waters the orchard?');
  await expect(pre).toContainText('Which Friday is harvest?');
  await expect(pre).toContainText(
    '- 0:03 Priya: Someone should water the orchard.',
  );
  await expect(pre).toContainText('- 0:08 Priya: Harvest is soon.');
  await expect(pre).toContainText(
    '- 0:14 You: I can bring the spare watering cans.',
  );
  await expect(pre).not.toContainText('voiceProcessingIO');

  // Disclosures start collapsed.
  await expect(dialog.locator('details[open]')).toHaveCount(0);
  await dialog.locator('summary', { hasText: 'Choose cues (2 of 2)' }).click();
  await dialog.locator('summary', { hasText: 'Choose lines (3 of 3)' }).click();

  // Uncheck one cue and one line.
  await dialog
    .getByRole('checkbox', { name: /Which Friday is harvest\?/ })
    .uncheck();
  await dialog
    .getByRole('checkbox', { name: /Someone should water the orchard\./ })
    .uncheck();

  await expect(pre).toContainText('Who waters the orchard?');
  await expect(pre).not.toContainText('Which Friday is harvest?');
  await expect(pre).not.toContainText('- 0:03 Priya:');
  await expect(pre).toContainText('- 0:08 Priya: Harvest is soon.');
  await expect(pre).toContainText(
    '- 0:14 You: I can bring the spare watering cans.',
  );

  // Unchecking the Cues shown section hides its disclosure and omits the section.
  await dialog
    .getByRole('checkbox', { name: 'Cues shown', exact: true })
    .uncheck();
  await expect(pre).not.toContainText('## Cues shown');
  await expect(
    dialog.locator('summary', { hasText: /Choose cues/ }),
  ).toHaveCount(0);

  // Re-checking Cues shown restores it.
  await dialog
    .getByRole('checkbox', { name: 'Cues shown', exact: true })
    .check();
  await expect(pre).toContainText('## Cues shown');
  await expect(pre).toContainText('Who waters the orchard?');

  const expectedPreview = (await pre.textContent()) ?? '';
  await dialog
    .getByRole('button', { name: 'Choose destination', exact: true })
    .click();
  await expect(dialog).toHaveCount(0);
  expect(await page.evaluate(() => window.historyTest.exports())).toEqual([
    expectedPreview,
  ]);
});
