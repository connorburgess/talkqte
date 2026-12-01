// Scratch: screenshots. Not committed.
import { test, type Page } from '@playwright/test';
import type {} from '../fixtures/native-microphone';
const OUT = process.env.SHOT!;
async function open(page: Page) {
  await page.emulateMedia({ reducedMotion: 'reduce' });
  await page.route(/:\d+\/(\?.*)?$/, async (route) => {
    if (route.request().resourceType() !== 'document') return route.continue();
    const r = await route.fetch();
    await route.fulfill({ response: r, body: (await r.text()).replace('/src/main.tsx', '/tests/fixtures/native-direct-calendar.ts') });
  });
  await page.goto(`/?dcMode=connected&live&keys=set`);
  await page.waitForFunction(() => !!window.directCalendarTest);
}
for (const [size, w, h] of [['wide', 1320, 880], ['min', 880, 640]] as const) {
  test(`${size}`, async ({ page }) => {
    await page.setViewportSize({ width: w, height: h });
    await open(page);
    await page.locator('.calendar-event-row', { hasText: 'Northwind' }).waitFor();
    await page.waitForTimeout(300);
    await page.screenshot({ path: `${OUT}-${size}-home.png`, fullPage: true });
    if (OUT.includes('after')) {
      await page.locator('.calendar-event-row', { hasText: 'Northwind' }).click();
      await page.waitForTimeout(300);
      await page.screenshot({ path: `${OUT}-${size}-selected.png`, fullPage: true });
    } else {
      await page.locator('.calendar-event-row', { hasText: 'Northwind' }).click();
      await page.waitForTimeout(300);
      await page.screenshot({ path: `${OUT}-${size}-selected.png`, fullPage: true });
    }
  });
}
