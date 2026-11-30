// Google-only calendar sign-in (the alpha state): before Connect, one plain
// note says what Google's testing stage will show. Fictional fixture only:
// no Google account, browser sign-in or network request.
import { expect, test, type Page } from '@playwright/test';

async function openCapture(page: Page, mode: string) {
  await page.route(/:\d+\/(\?.*)?$/, async (route) => {
    if (route.request().resourceType() !== 'document') return route.continue();
    const response = await route.fetch();
    await route.fulfill({
      response,
      body: (await response.text()).replace(
        '/src/main.tsx',
        '/tests/fixtures/native-direct-calendar.ts',
      ),
    });
  });
  await page.goto(`/?dcMode=${mode}&live&keys=set`);
  await page.waitForFunction(() => !!window.directCalendarTest);
  await page.getByRole('button', { name: 'Settings', exact: true }).click();
  await page
    .getByRole('navigation', { name: 'Settings sections' })
    .getByRole('link', { name: 'Capture & prompts', exact: true })
    .click();
}

for (const width of [1280, 390]) {
  test(`Google-only: the testing-stage note sits before Connect and describes it at ${width}px`, async ({
    page,
  }) => {
    await page.setViewportSize({ width, height: 900 });
    await openCapture(page, 'googleOnly');
    const google = page.locator('[data-direct-provider="google"]');
    await expect(
      page.locator('[data-direct-provider="microsoft"]'),
    ).toHaveCount(0);
    const note = google.getByText(/hasn’t verified TalkQTE yet/);
    const connect = google.getByRole('button', {
      name: 'Connect Google Calendar',
    });
    await expect(note).toBeVisible();
    await expect(note).toContainText('every seven days');
    await expect(connect).toHaveAccessibleDescription(
      /choose Advanced, then continue/,
    );
    expect((await note.boundingBox())!.y).toBeLessThan(
      (await connect.boundingBox())!.y,
    );
    // Calm wording: no alarm language.
    await expect(note).not.toContainText(/warning|unsafe|danger/i);
    expect(
      await page.evaluate(
        () => document.documentElement.scrollWidth > window.innerWidth,
      ),
    ).toBe(false);
  });
}
