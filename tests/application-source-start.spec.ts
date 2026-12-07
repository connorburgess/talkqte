import { expect, test, type Page } from '@playwright/test';
import type {} from './fixtures/native-microphone';

// Simplified zero-picker live session start: there is no Listen to selector or
// application picker in the notebook. On macOS, Start live session captures the
// microphone (You) and global system audio (Them) automatically; on Windows
// and Linux it captures the microphone only. The fixture stands in for the
// native side; no device, stream or permission is involved.

async function notebook(page: Page, query = '/?live&keys=set') {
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
  await page.goto(query);
}

const liveStarts = (page: Page) =>
  page.evaluate(() => window.captureTest.liveStarts);
const hostCalls = (page: Page) =>
  page.evaluate(() => window.captureTest.applicationAudio);
const start = (page: Page) =>
  page.getByRole('button', { name: 'Start live session', exact: true });

test('macOS has no app picker and Start live session names audio destinations without guessing sources or showing idle tips', async ({
  page,
}) => {
  await notebook(page, '/?live&keys=set');
  await expect(page.getByRole('region', { name: 'Listen to' })).toHaveCount(0);
  await expect(
    page.getByRole('button', { name: 'List applications' }),
  ).toHaveCount(0);
  // No provider copy under the heading; Details names them.
  await expect(page.locator('.session-ready-details > summary')).toHaveText(
    'Details',
  );
  await page.locator('.session-ready-details > summary').click();
  await expect(
    page.getByText(
      'Start sends session audio to Deepgram; recent lines to Anthropic.',
      { exact: true },
    ),
  ).toBeVisible();
  await expect(page.getByRole('region', { name: 'Session' })).not.toContainText(
    /Audio & headphones tip|Nothing is captured until you start/,
  );
  await expect(start(page)).toBeEnabled();
  await start(page).click();
  await expect.poll(() => liveStarts(page)).toEqual([{}]);
  expect(await hostCalls(page)).toEqual([]);
});

test('Windows start names audio destinations with no app picker', async ({
  page,
}) => {
  await notebook(page, '/?platform=windows&live&keys=set');
  await expect(page.getByRole('region', { name: 'Listen to' })).toHaveCount(0);
  // No provider copy under the heading; Details names them.
  await expect(page.locator('.session-ready-details > summary')).toHaveText(
    'Details',
  );
  await page.locator('.session-ready-details > summary').click();
  await expect(
    page.getByText(
      'Start sends session audio to Deepgram; recent lines to Anthropic.',
      { exact: true },
    ),
  ).toBeVisible();
  await start(page).click();
  await expect.poll(() => liveStarts(page)).toEqual([{}]);
  expect(await hostCalls(page)).toEqual([]);
});
