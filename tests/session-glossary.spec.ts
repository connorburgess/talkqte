import { expect, test, type Page } from '@playwright/test';
import { openLiveTranscript } from './fixtures/live-transcript';
import type {} from './fixtures/native-meeting-history';
import type {} from './fixtures/native-meeting-qa';

const sentinel = 'Fictional jade orchestra 701';
const lines = Array.from({ length: 40 }, (_, i) => ({
  id: 'stage-' + i,
  atMs: i * 1000,
  speaker: 'You',
  text:
    i === 0
      ? 'Check FOH2 lighting.'
      : i === 1
        ? 'Ready for (foh)?'
        : 'The stage crew is checking the curtains for scene ' + i + '.',
}));
const manage = (page: Page) =>
  page.getByRole('button', { name: 'Glossary', exact: true });
const lookup = (page: Page) =>
  page.getByRole('button', { name: /^My definitions at/ });
async function add(page: Page) {
  await manage(page).press('Enter');
  const dialog = page.getByRole('dialog', { name: 'Glossary' });
  await dialog.getByLabel('Term', { exact: true }).fill('FOH');
  await dialog.getByLabel('Definition', { exact: true }).fill(sentinel);
  await dialog.getByRole('button', { name: 'Add term' }).press('Enter');
  await expect(dialog.getByText(sentinel)).toBeVisible();
  return dialog;
}

for (const width of [390, 1440]) {
  test(
    'Read and correct a definition without moving the transcript at ' + width,
    async ({ page }) => {
      await openLiveTranscript(page, width);
      await page.evaluate(
        (transcript) =>
          window.liveTest.publish({ transcript, elapsedMs: 40000 }),
        lines,
      );
      const dialog = await add(page);
      await dialog.getByLabel('Term', { exact: true }).fill('foh');
      await expect(dialog.getByRole('alert')).toBeVisible();
      await dialog.getByRole('button', { name: 'Edit FOH' }).press('Enter');
      await dialog
        .getByLabel('Definition', { exact: true })
        .fill('Front of house');
      await dialog.getByRole('button', { name: 'Save changes' }).press('Enter');
      await expect(dialog.getByText(sentinel)).toHaveCount(0);
      expect(
        await dialog.evaluate((el) => el.scrollWidth <= el.clientWidth),
      ).toBe(true);
      await page.keyboard.press('Escape');
      await expect(manage(page)).toBeFocused();

      // Search finds both strings. Only the whole term has a definition.
      const search = page.getByRole('searchbox', {
        name: 'Find in live transcript',
      });
      await search.fill('FOH');
      await expect(page.locator('.live-find')).toContainText('1 of 2');
      await expect(lookup(page)).toHaveCount(0);
      await search.press('Escape');
      await expect(lookup(page)).toHaveCount(1);
      await expect(
        page
          .locator('#transcript-line-stage-1')
          .getByRole('button', { name: /My definitions/ }),
      ).toBeVisible();
      const panel = page.locator('#transcript-panel');
      await panel.evaluate((el) => {
        el.scrollTop = 0;
      });
      await lookup(page).focus();
      const position = () =>
        lookup(page).evaluate((el) => el.getBoundingClientRect().top);
      const before = await position();
      await page.keyboard.press('Enter');
      const reading = page.getByRole('dialog', { name: 'My definitions' });
      await expect(reading).toContainText('Front of house');
      await page.evaluate(() =>
        window.liveTest.say('The rehearsal continues.'),
      );
      await reading.getByRole('button', { name: 'Close' }).press('Enter');
      await expect(lookup(page)).toBeFocused();
      expect(await position()).toBeCloseTo(before, 0);
      await manage(page).click();
      await dialog.getByRole('button', { name: 'Remove FOH' }).press('Enter');
      await expect(dialog.getByText('Front of house')).toHaveCount(0);
      await page.keyboard.press('Escape');
      await expect(lookup(page)).toHaveCount(0);
    },
  );
}

test('Private definition never crosses the notebook boundary or survives Stop', async ({
  page,
}) => {
  const output: string[] = [];
  page.on('console', (msg) => output.push(msg.text()));
  page.on('pageerror', (error) => output.push(error.message));
  page.on('request', (req) => output.push(req.url(), req.postData() ?? ''));
  await openLiveTranscript(page, 1024);
  await page.evaluate(
    ({ transcript, privateText }) => {
      const ipc = (
        window as unknown as {
          __TAURI_INTERNALS__: {
            invoke: (...args: unknown[]) => Promise<unknown>;
          };
        }
      ).__TAURI_INTERNALS__;
      const invoke = ipc.invoke;
      ipc.invoke = (...args) => {
        if (JSON.stringify(args).includes(privateText))
          console.error('Unexpected private IPC payload');
        if (args[0] === 'ask_question') console.debug('ask_question');
        return invoke(...args);
      };
      return window.liveTest.publish({ transcript });
    },
    { transcript: lines.slice(0, 2), privateText: sentinel },
  );
  const dialog = await add(page);
  await dialog.getByRole('button', { name: 'Close' }).click();
  await page.getByRole('tab', { name: 'Ask', exact: true }).click();
  await page
    .getByRole('textbox', { name: 'Your question' })
    .fill('What is ready?');
  await page.getByRole('button', { name: 'Send', exact: true }).click();
  await expect
    .poll(() =>
      page.evaluate(() =>
        window.qaTest.calls.some((c) => c.command === 'ask_question'),
      ),
    )
    .toBe(true);
  await page.getByRole('tab', { name: /Transcript/i }).click();
  await expect(lookup(page)).toHaveCount(1);
  await manage(page).click();
  await expect(dialog.getByText(sentinel)).toBeVisible();
  await page.evaluate(() => window.liveTest.publish({ status: 'ended' }));
  await expect(dialog).toHaveCount(0);
  await expect(manage(page)).toHaveCount(0);
  await page
    .getByRole('button', { name: 'Export Markdown…', exact: true })
    .click();
  const review = page.getByRole('dialog', { name: 'Review your export' });
  await review
    .getByRole('checkbox', { name: 'Include transcript and shown cues' })
    .check();
  await review.getByRole('button', { name: 'Choose destination' }).click();
  await expect(review).toHaveCount(0);
  const data = await page.evaluate(() => ({
    saved: window.historyTest.meetings(),
    exported: window.liveTest.exports(),
    ask: window.qaTest.calls,
    local: { ...localStorage },
    session: { ...sessionStorage },
  }));
  expect(JSON.stringify(data.saved)).toContain('Ready for (foh)?');
  expect(data.exported[0]).toContain('Ready for (foh)?');
  expect(JSON.stringify(data)).not.toContain(sentinel);
  expect(output.join(' ')).toContain('ask_question');
  expect(output.join(' ')).not.toContain('Unexpected private IPC payload');
  expect(output.join(' ')).not.toContain(sentinel);
  await page.evaluate(
    (transcript) => window.liveTest.publish({ status: 'running', transcript }),
    lines,
  );
  await page.getByRole('tab', { name: /Transcript/i }).click();
  await manage(page).click();
  await expect(dialog).toBeVisible();
  await expect(dialog.getByText(sentinel)).toHaveCount(0);
  await page.keyboard.press('Escape');
  await expect(lookup(page)).toHaveCount(0);
});

test('A full glossary still allows corrections and removal', async ({
  page,
}) => {
  await openLiveTranscript(page, 390);
  const dialog = await add(page);
  const term = dialog.getByLabel('Term', { exact: true });
  const definition = dialog.getByLabel('Definition', { exact: true });
  for (let i = 1; i < 20; i++) {
    await term.fill('Stage ' + i);
    await definition.fill('Theatre ' + i);
    await definition.press('Enter');
  }
  await expect(dialog.getByText(/20 terms saved/)).toBeVisible();
  await term.fill('Extra');
  await definition.fill('Overflow');
  await expect(dialog.getByRole('button', { name: 'Add term' })).toBeDisabled();
  await dialog.getByRole('button', { name: 'Edit FOH' }).click();
  await definition.fill('Front of house');
  await definition.press('Enter');
  await expect(dialog.getByText('Front of house')).toBeVisible();
  await dialog.getByRole('button', { name: 'Remove FOH' }).click();
  await expect(dialog.getByText(/20 terms saved/)).toHaveCount(0);
});
