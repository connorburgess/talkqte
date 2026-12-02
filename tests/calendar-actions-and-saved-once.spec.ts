// Home wording pass. The agenda-off bar has one bordered action at a time,
// named for what it opens. After a meeting, "Saved to Meetings" is said once,
// with the saved name and a way to it. Fictional fixtures only: no calendar,
// Google account, microphone, provider or network request.
import { expect, test, type Page } from '@playwright/test';
import type {} from './fixtures/native-microphone';

async function open(page: Page, mode: string) {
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
}

test('with Google sign-in available, Connect Google Calendar is the one bordered action and Apple Calendar the quieter one', async ({
  page,
}) => {
  await open(page, 'googleOnly');
  const bar = page.getByRole('region', { name: 'Apple Calendar agenda' });
  const connect = bar.getByRole('button', { name: 'Connect Google Calendar' });
  const apple = bar.getByRole('button', { name: 'Use Apple Calendar' });
  await expect(connect).toHaveClass(/secondary-button/);
  await expect(apple).toHaveClass(/text-button/);
  await expect(apple).not.toHaveClass(/secondary-button/);
  await expect(
    bar.getByRole('button', { name: /Turn on agenda|Connect calendars/ }),
  ).toHaveCount(0);
});

test('with no direct calendar to connect, Use Apple Calendar is the bordered action', async ({
  page,
}) => {
  await open(page, 'unconfigured');
  const bar = page.getByRole('region', { name: 'Apple Calendar agenda' });
  await expect(bar.getByRole('button', { name: /^Connect/ })).toHaveCount(0);
  await expect(
    bar.getByRole('button', { name: 'Use Apple Calendar' }),
  ).toHaveClass(/secondary-button/);
});

test('after a meeting, Saved to Meetings is said once, with its name and the way to it', async ({
  page,
}) => {
  await open(page, 'googleOnly');
  await page.evaluate(async () => {
    await window.liveTest.publish({
      live: true,
      status: 'running',
      transcript: [],
      cue: null,
    });
    await window.liveTest.publish({
      status: 'ended',
      elapsedMs: 600_000,
      meetingTitle: 'Fictional garden committee',
      transcript: [
        {
          id: 't1-0-0',
          atMs: 5_000,
          speaker: 'You',
          text: 'The fictional greenhouse rota needs two more names.',
        },
      ],
      cue: null,
    });
  });
  const sessionHeader = page.getByRole('region', { name: 'Session' });
  await expect(page.locator('.keep-history.is-kept')).toHaveCount(0);
  await expect(sessionHeader.locator('.session-badge')).toHaveText('Saved');
  await expect(sessionHeader.locator('.session-ended-kept')).toHaveText(
    '“Fictional garden committee”',
  );
  const openInMeetings = sessionHeader.getByRole('button', {
    name: 'Open in Meetings',
  });
  await expect(openInMeetings).toHaveCount(1);

  await openInMeetings.click();
  await expect(
    page.getByRole('heading', {
      level: 1,
      name: 'Fictional garden committee',
    }),
  ).toBeVisible();
});
