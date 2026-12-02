// Prepare this meeting: selecting a Home agenda meeting opens its
// preparation in place (when, where, Join, Start live session), with one
// primary Start at a time. Join names the event; the native side opens the
// event's own link. Fictional direct-calendar fixtures only: no Google or
// Microsoft account, browser, microphone, provider or network request.
import AxeBuilder from '@axe-core/playwright';
import { expect, test, type Page } from '@playwright/test';
import type {} from './fixtures/native-microphone';

async function open(page: Page, mode = 'connected') {
  // Pin before the fixture's 10:00–10:45 meeting so wall-clock CI time never flips it to NOW.
  await page.clock.install({ time: new Date(2026, 11, 2, 9, 0, 0) });
  await page.emulateMedia({ reducedMotion: 'reduce' });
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
  if (mode === 'connected') {
    // Wait until the initial status read (after listener registration) has rendered
    // so subsequent pushStatus() calls cannot race ahead of watchDirectCalendar.
    await expect(row(page, 'Northwind Q4 launch readiness')).toBeVisible();
  }
}

const row = (page: Page, title: string) =>
  page.locator('.calendar-event-row', { hasText: title });
const preparing = (page: Page, title: string) =>
  page.getByRole('group', { name: `Preparing ${title}` });
const headerStart = (page: Page) =>
  page.locator('.session-strip').getByRole('button', {
    name: 'Start live session',
    exact: true,
  });
const calls = (page: Page, cmd: string) =>
  page.evaluate(
    (name) =>
      window
        .directCalendarTest!.calls()
        .filter((call) => call.cmd === name)
        .map((call) => call.args),
    cmd,
  );

for (const [size, width, height] of [
  ['usual', 1320, 880],
  ['smallest', 880, 640],
] as const) {
  test(`${size} window: selecting a meeting opens its preparation in place, with Join and one primary Start`, async ({
    page,
  }) => {
    await page.setViewportSize({ width, height });
    await open(page);
    const title = 'Northwind Q4 launch readiness';
    await expect(headerStart(page)).toHaveClass(/primary-button/);
    await row(page, title).click();

    const panel = preparing(page, title);
    await expect(panel).toBeVisible();
    // The row keeps the time and calendar; the panel adds the day and source.
    await expect(row(page, title)).toContainText(/10:00\s*[–-]\s*10:45/);
    await expect(panel.locator('.calendar-prepared-when')).toHaveText(
      /^Today · .+ · Google Calendar$/,
    );
    const panelStart = panel.getByRole('button', {
      name: 'Start live session',
    });
    await expect(panelStart).toHaveClass(/primary-button/);
    // One primary Start at a time.
    await expect(headerStart(page)).toHaveClass(/secondary-button/);
    await expect(page.locator('.primary-button:visible')).toHaveCount(1);

    // The engine has the title before Start, for prior-context ranking.
    await expect
      .poll(() => calls(page, 'select_prepared_meeting'))
      .toContainEqual(expect.objectContaining({ title }));

    // Join names the event, never a URL.
    await panel.getByRole('button', { name: 'Join' }).click();
    expect(await calls(page, 'open_meeting_link')).toEqual([
      {
        provider: 'google',
        accountId: 'acc-google-work',
        calendarId: 'g-primary',
        eventId: 'evt-g-design-sync',
      },
    ]);

    // Nothing spills sideways at this size.
    expect(
      await page.evaluate(
        () => document.documentElement.scrollWidth > innerWidth,
      ),
    ).toBe(false);
    for (const button of await panel.getByRole('button').all())
      expect((await button.boundingBox())!.height).toBeGreaterThanOrEqual(34);

    // Unselect returns to the free working copy and the usual Start.
    await panel.getByRole('button', { name: 'Unselect' }).click();
    await expect(panel).toHaveCount(0);
    await expect(headerStart(page)).toHaveClass(/primary-button/);
    await expect
      .poll(async () => (await calls(page, 'unselect_prepared_meeting')).length)
      .toBe(1);
  });
}

test('Start live session in the preparation starts that meeting by its title', async ({
  page,
}) => {
  await open(page);
  const title = 'Solstice partner architecture review';
  await row(page, title).click();
  await preparing(page, title)
    .getByRole('button', { name: 'Start live session' })
    .click();
  await expect
    .poll(() => page.evaluate(() => window.captureTest.liveStarts))
    .toEqual([{ title }]);
});

test('Join is offered only for a link the app can open; otherwise it says where to join', async ({
  page,
}) => {
  await open(page);
  await page.evaluate(async () => {
    const status = window.directCalendarTest!.status();
    await window.directCalendarTest!.pushStatus({
      ...status,
      revision: status.revision + 1,
      events: status.events.map((event) =>
        event.id === 'evt-g-design-sync'
          ? { ...event, meetingUrl: 'https://example.com/fictional-meeting' }
          : event,
      ),
    });
  });
  const title = 'Northwind Q4 launch readiness';
  await row(page, title).click();
  const panel = preparing(page, title);
  await expect(panel).toBeVisible();
  await expect(panel.getByRole('button', { name: 'Join' })).toHaveCount(0);
  await expect(panel).toContainText('Join from your calendar.');
});

test('Clear and Ad-hoc session still work, and the preparation has no accessibility violations', async ({
  page,
}) => {
  await open(page);
  const title = 'Northwind Q4 launch readiness';
  await row(page, title).click();
  await expect(preparing(page, title)).toBeVisible();
  const axe = await new AxeBuilder({ page })
    .include('.calendar-agenda-panel')
    .withTags(['wcag2a', 'wcag2aa', 'wcag21aa', 'wcag22aa'])
    .analyze();
  expect(axe.violations).toEqual([]);

  const titleField = page.getByLabel(/Meeting title/);
  await expect(titleField).toHaveValue(title);
  await page.getByRole('button', { name: 'Ad-hoc session' }).click();
  await expect(preparing(page, title)).toHaveCount(0);
  await expect(headerStart(page)).toHaveClass(/primary-button/);

  await row(page, title).click();
  await expect(titleField).toHaveValue(title);
  await page.getByRole('button', { name: 'Clear', exact: true }).click();
  await expect(titleField).toHaveValue('');
  // Clearing the title alone leaves the meeting unselected, as before.
  await expect(preparing(page, title)).toHaveCount(0);
});

test('hovering an expanded prepared meeting row (including an ongoing is-now meeting) keeps no inner border in light or dark mode', async ({
  page,
}) => {
  await open(page);
  await page.evaluate(async () => {
    const nowMs = Date.now();
    const start = new Date(nowMs - 10 * 60_000).toISOString();
    const end = new Date(nowMs + 20 * 60_000).toISOString();
    const status = window.directCalendarTest!.status();
    await window.directCalendarTest!.pushStatus({
      ...status,
      revision: status.revision + 1,
      events: status.events.map((event) =>
        event.id === 'evt-ms-ops-review'
          ? { ...event, start: { dateTime: start }, end: { dateTime: end } }
          : event,
      ),
    });
  });

  for (const [title, expectNow] of [
    ['Northwind Q4 launch readiness', false],
    ['Solstice partner architecture review', true],
  ] as const) {
    const button = row(page, title);
    await button.click();
    await expect(preparing(page, title)).toBeVisible();
    await expect(button).toHaveClass(/is-prepared/);
    if (expectNow) {
      await expect(button).toHaveClass(/is-now/);
    }

    for (const colorScheme of ['light', 'dark'] as const) {
      await page.emulateMedia({ colorScheme, reducedMotion: 'reduce' });
      await button.hover();
      const hoveredStyles = await button.evaluate((node) => {
        const style = getComputedStyle(node);
        return {
          borderTopColor: style.borderTopColor,
          borderRightColor: style.borderRightColor,
          borderBottomColor: style.borderBottomColor,
          borderLeftColor: style.borderLeftColor,
          backgroundColor: style.backgroundColor,
        };
      });
      expect(hoveredStyles).toEqual({
        borderTopColor: 'rgba(0, 0, 0, 0)',
        borderRightColor: 'rgba(0, 0, 0, 0)',
        borderBottomColor: 'rgba(0, 0, 0, 0)',
        borderLeftColor: 'rgba(0, 0, 0, 0)',
        backgroundColor: 'rgba(0, 0, 0, 0)',
      });
    }
  }
});
