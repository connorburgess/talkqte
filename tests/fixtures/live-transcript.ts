import type { Locator, Page } from '@playwright/test';
import type {} from './native-microphone';

export async function openLiveTranscript(
  page: Page,
  width: number,
  path = '/?keys=set',
) {
  await page.emulateMedia({ reducedMotion: 'reduce' });
  await page.setViewportSize({ width, height: 844 });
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
  await page.goto(path);
  await page.waitForFunction(() => !!window.liveTest);
  await page.evaluate(() => window.liveTest.start());
  await page.getByRole('tab', { name: /Transcript/i }).click();
}

export async function pressMouse(page: Page, button: Locator) {
  await button.hover();
  await page.mouse.down();
  await page.mouse.up();
}
