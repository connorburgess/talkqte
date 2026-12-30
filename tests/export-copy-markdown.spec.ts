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

async function mockClipboard(page: Page, mode: 'ok' | 'reject' | 'missing') {
  await page.evaluate((m) => {
    const win = window as unknown as { __copiedMarkdown?: string[] };
    win.__copiedMarkdown = [];
    if (m === 'missing') {
      Object.defineProperty(navigator, 'clipboard', {
        configurable: true,
        value: undefined,
      });
      return;
    }
    Object.defineProperty(navigator, 'clipboard', {
      configurable: true,
      value: {
        writeText: async (text: string) => {
          if (m === 'reject') {
            throw new DOMException(
              'Clipboard permission denied',
              'NotAllowedError',
            );
          }
          win.__copiedMarkdown?.push(text);
        },
      },
    });
  }, mode);
}

const copiedTexts = (page: Page) =>
  page.evaluate(
    () =>
      (window as unknown as { __copiedMarkdown?: string[] }).__copiedMarkdown ??
      [],
  );

const exportDialog = (page: Page) =>
  page.getByRole('dialog', { name: 'Review your export' });

test('ended-session export Copy Markdown copies filtered preview and clears status on change or close', async ({
  page,
}) => {
  await openNative(page);
  await mockClipboard(page, 'ok');
  await page.evaluate(() =>
    window.liveTest.publish({
      live: true,
      status: 'ended',
      notes: 'Fictional botanical conservatory handover.',
      speakerNames: { 0: 'Priya' },
      speakerMerges: { 1: 0 },
      transcript: [
        {
          id: 't-1',
          atMs: 5_000,
          speaker: 'Speaker 1',
          speakerId: 0,
          text: 'The fictional west vent needs a new seal.',
        },
        {
          id: 't-2',
          atMs: 12_000,
          speaker: 'Speaker 2',
          speakerId: 1,
          text: 'I will bring the spare rubber gasket.',
        },
      ],
      shownCues: [
        {
          atMs: 6_000,
          kind: 'You could ask',
          question: 'Who inspects the west vent?',
          evidence: 'The fictional west vent needs a new seal.',
        },
        {
          atMs: 13_000,
          kind: 'You could ask',
          question: 'When does the gasket arrive?',
          evidence: 'I will bring the spare rubber gasket.',
        },
      ],
      cue: null,
    }),
  );

  await page
    .getByRole('button', { name: 'Export Markdown…', exact: true })
    .click();
  const dialog = exportDialog(page);
  await expect(dialog).toBeVisible();
  const pre = dialog.locator('pre');
  const copyBtn = dialog.getByRole('button', {
    name: 'Copy Markdown',
    exact: true,
  });
  const status = dialog.getByRole('status');

  // Copy initial notes-only preview.
  const initialPreview = (await pre.textContent()) ?? '';
  await copyBtn.click();
  await expect(status).toHaveText('Copied to clipboard.');
  expect(await copiedTexts(page)).toEqual([initialPreview]);

  // Toggling keep-meeting clears the copy status and updates preview.
  await dialog
    .getByRole('checkbox', { name: 'Include transcript and shown cues' })
    .check();
  await expect(status).toHaveText('');
  await expect(pre).toContainText('Who inspects the west vent?');

  // Uncheck one cue and one transcript line, then copy via keyboard.
  await dialog.locator('summary', { hasText: 'Choose cues (2 of 2)' }).click();
  await dialog.locator('summary', { hasText: 'Choose lines (2 of 2)' }).click();
  await dialog
    .getByRole('checkbox', { name: /Who inspects the west vent\?/ })
    .uncheck();
  await dialog
    .getByRole('checkbox', {
      name: /The fictional west vent needs a new seal\./,
    })
    .uncheck();

  await expect(pre).not.toContainText('Who inspects the west vent?');
  await expect(pre).toContainText('When does the gasket arrive?');
  await expect(pre).not.toContainText(
    'The fictional west vent needs a new seal.',
  );
  await expect(pre).toContainText(
    '- 0:12 Priya: I will bring the spare rubber gasket.',
  );
  const filteredPreview = (await pre.textContent()) ?? '';

  // The button is off while the preview updates, and focus() does not wait.
  await expect(copyBtn).toBeEnabled();
  await copyBtn.focus();
  await page.keyboard.press('Enter');
  await expect(status).toHaveText('Copied to clipboard.');
  expect(await copiedTexts(page)).toEqual([initialPreview, filteredPreview]);

  // Closing and reopening clears the status note.
  await dialog.getByRole('button', { name: 'Cancel', exact: true }).click();
  await expect(dialog).toHaveCount(0);
  // Long enough after the last press there that this one is a new one.
  await page.waitForTimeout(650);
  await page
    .getByRole('button', { name: 'Export Markdown…', exact: true })
    .click();
  await expect(exportDialog(page)).toBeVisible();
  await expect(exportDialog(page).getByRole('status')).toHaveText('');
});

test('kept-meeting export Copy Markdown copies filtered preview and falls back when clipboard fails', async ({
  page,
}) => {
  await openNative(page);
  await mockClipboard(page, 'ok');
  await page.evaluate(() =>
    window.historyTest.add({
      title: 'Fictional harbor ferry schedule',
      startedAtMs: Date.UTC(2026, 10, 12, 10, 15),
      durationMs: 240_000,
      sources: 'both',
      microphone: { backend: 'voiceProcessingIO' },
      notes: 'Confirm winter dock maintenance window.',
      speakerNames: { 0: 'Priya' },
      speakerMerges: { 1: 0 },
      cues: [
        {
          atMs: 4_000,
          kind: 'You could ask',
          question: 'Which pier closes first?',
          evidence: 'North pier closes Monday.',
        },
        {
          atMs: 9_000,
          kind: 'You could ask',
          question: 'Is the backup barge fueled?',
          evidence: 'Backup barge is fueled.',
        },
      ],
      transcript: [
        {
          atMs: 3_000,
          label: 'them',
          speakerId: 0,
          text: 'North pier closes Monday.',
        },
        {
          atMs: 8_000,
          label: 'them',
          speakerId: 1,
          text: 'Backup barge is fueled.',
        },
        {
          atMs: 14_000,
          label: 'you',
          text: 'I will post the updated timetable.',
        },
      ],
    }),
  );

  await page.getByRole('button', { name: 'Meetings', exact: true }).click();
  await page
    .locator('button.history-item', {
      hasText: 'Fictional harbor ferry schedule',
    })
    .click();
  await page
    .getByRole('button', { name: 'Export Markdown…', exact: true })
    .click();

  const dialog = exportDialog(page);
  await expect(dialog).toBeVisible();
  const pre = dialog.locator('pre');
  const copyBtn = dialog.getByRole('button', {
    name: 'Copy Markdown',
    exact: true,
  });
  const status = dialog.getByRole('status');

  // Uncheck one cue and one transcript line.
  await dialog.locator('summary', { hasText: 'Choose cues (2 of 2)' }).click();
  await dialog.locator('summary', { hasText: 'Choose lines (3 of 3)' }).click();
  await dialog
    .getByRole('checkbox', { name: /Which pier closes first\?/ })
    .uncheck();
  await dialog
    .getByRole('checkbox', { name: /North pier closes Monday\./ })
    .uncheck();

  await expect(pre).not.toContainText('Which pier closes first?');
  await expect(pre).toContainText('Is the backup barge fueled?');
  await expect(pre).not.toContainText('North pier closes Monday.');
  await expect(pre).toContainText('- 0:08 Priya: Backup barge is fueled.');
  await expect(pre).not.toContainText('voiceProcessingIO');

  const filteredPreview = (await pre.textContent()) ?? '';
  await copyBtn.click();
  await expect(status).toHaveText('Copied to clipboard.');
  expect(await copiedTexts(page)).toEqual([filteredPreview]);

  // Changing section checkbox clears the copy status.
  await dialog
    .getByRole('checkbox', { name: 'Cues shown', exact: true })
    .uncheck();
  await expect(status).toHaveText('');
  await expect(pre).not.toContainText('## Cues shown');

  // Clipboard refusal falls back to selecting the preview text and showing guidance.
  await mockClipboard(page, 'reject');
  const noCuesPreview = (await pre.textContent()) ?? '';
  await copyBtn.click();
  await expect(status).toHaveText(
    'Copying is blocked here. The preview text is selected, so you can copy it yourself.',
  );
  const selectedText = await page.evaluate(
    () => window.getSelection()?.toString() ?? '',
  );
  expect(selectedText.trim()).toBe(noCuesPreview.trim());
});

test('ended-session export handles unavailable clipboard gracefully', async ({
  page,
}) => {
  await openNative(page);
  await mockClipboard(page, 'missing');
  await page.evaluate(() =>
    window.liveTest.publish({
      live: true,
      status: 'ended',
      notes: 'Fictional lighthouse lamp check.',
      transcript: [],
      shownCues: [],
      cue: null,
    }),
  );

  await page
    .getByRole('button', { name: 'Export Markdown…', exact: true })
    .click();
  const dialog = exportDialog(page);
  await expect(dialog).toBeVisible();
  const pre = dialog.locator('pre');
  const expectedPreview = (await pre.textContent()) ?? '';

  await dialog
    .getByRole('button', { name: 'Copy Markdown', exact: true })
    .click();
  await expect(dialog.getByRole('status')).toHaveText(
    'Copying is blocked here. The preview text is selected, so you can copy it yourself.',
  );
  const selectedText = await page.evaluate(
    () => window.getSelection()?.toString() ?? '',
  );
  expect(selectedText.trim()).toBe(expectedPreview.trim());
});
