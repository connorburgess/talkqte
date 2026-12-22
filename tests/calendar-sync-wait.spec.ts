import AxeBuilder from '@axe-core/playwright';
import { expect, test, type Page } from '@playwright/test';

// Fictional accounts and calendars only. The page clock starts at 14:00:20
// New York time, so the fixture's 90-second wait ends at 14:01:50 and is
// shown rounded up to the minute, as 14:02.
test.use({ timezoneId: 'America/New_York' });

async function openApp(page: Page, query: string) {
  await page.clock.install({ time: new Date('2026-12-22T14:00:20-05:00') });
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
  await page.goto(`/?${query}&live&keys=set`);
  await page.waitForFunction(() => !!window.directCalendarTest);
}

async function openCalendars(page: Page) {
  await page.getByRole('button', { name: 'Settings', exact: true }).click();
  await page
    .getByRole('navigation', { name: 'Settings sections' })
    .getByRole('link', { name: 'Capture & prompts', exact: true })
    .click();
}

const card = (page: Page, id = 'acc-google-work') =>
  page.locator(`article[data-account-id="${id}"]`);
const agenda = (page: Page) =>
  page.getByRole('region', { name: 'Calendar agenda' });
const syncButton = (page: Page) =>
  card(page).getByRole('button', { name: 'Sync alex@northwind.example now' });

async function openGlance(page: Page) {
  await page
    .getByRole('region', { name: 'Session' })
    .getByRole('button', { name: 'Start live session', exact: true })
    .click();
  await page
    .getByRole('button', { name: 'Schedule glance', exact: true })
    .click();
  return page.getByRole('region', { name: 'Schedule glance' });
}

test.describe('wait states', () => {
  test('a waiting account shows the wait deadline once, not the five-minute schedule', async ({
    page,
  }) => {
    await openApp(page, 'dcMode=waiting');
    await openCalendars(page);
    const wait = card(page).getByRole('status').filter({ hasText: 'wait' });
    await expect(wait).toHaveCount(1);
    await expect(wait).toContainText(
      'Google Calendar asked TalkQTE to wait. Sync can resume after 14:02.',
    );
    // The next automatic sync, at 14:05, is not the wait.
    await expect(card(page)).not.toContainText('14:05');
    await expect(syncButton(page)).toBeDisabled();
  });

  test('a wait that ends another day names the day', async ({ page }) => {
    await openApp(page, 'dcMode=waiting&dcWaitSeconds=86400');
    await openCalendars(page);
    await expect(card(page)).toContainText(
      'Sync can resume after 14:01 on Wed, Dec 23.',
    );
  });

  test('once the wait ends the time goes and the message stays true, then clears when sync recovers', async ({
    page,
  }) => {
    await openApp(page, 'dcMode=waiting');
    await openCalendars(page);
    await expect(card(page)).toContainText('Sync can resume after');
    await page.clock.fastForward(125_000);
    await expect(card(page)).not.toContainText('Sync can resume after');
    await expect(card(page)).toContainText(
      'The calendar provider asked TalkQTE to wait before trying again.',
    );
    await syncButton(page).click();
    await expect(card(page)).toHaveAttribute('data-account-state', 'ready');
    await expect(card(page)).not.toContainText('asked TalkQTE to wait');
  });

  test('a sync the provider refuses is explained on the account, with no alert left after recovery', async ({
    page,
  }) => {
    await openApp(page, 'dcMode=connected&dcSyncLimited=true');
    await openCalendars(page);
    const section = page.getByRole('region', { name: 'Connected calendars' });
    await syncButton(page).click();
    await expect(card(page)).toContainText('Sync can resume after');
    await expect(section.getByRole('alert')).toHaveCount(0);
    // Another provider's account is not waiting.
    await expect(card(page, 'acc-ms-work')).not.toContainText('wait');
    // Coming back to the window does not ask again during the wait.
    const syncs = () =>
      page.evaluate(
        () =>
          window
            .directCalendarTest!.calls()
            .filter(
              (c) =>
                c.cmd === 'direct_calendar_sync' &&
                c.args.accountId === 'acc-google-work',
            ).length,
      );
    const before = await syncs();
    await page.clock.fastForward(61_000);
    await page.evaluate(() => window.dispatchEvent(new Event('focus')));
    await expect(section.getByRole('alert')).toHaveCount(0);
    expect(await syncs()).toBe(before);
  });

  test('after a restart during a wait, Notebook says the meetings have not loaded, not that the day is empty', async ({
    page,
  }) => {
    await openApp(page, 'dcMode=waitingRestart');
    const note = agenda(page).getByRole('status').filter({ hasText: 'loaded' });
    await expect(note).toHaveText(
      'Meetings from alex@northwind.example haven’t loaded yet. Sync can resume after 14:02.',
    );
    await expect(agenda(page)).toContainText('No meetings shown.');
    await expect(agenda(page)).not.toContainText('No meetings scheduled.');
    await expect(agenda(page)).not.toContainText('cached schedule');
    await expect(agenda(page)).not.toContainText(/reconnect/i);
    // Asking again during the wait would only be refused.
    await expect(
      agenda(page).getByRole('button', { name: 'Sync now' }),
    ).toHaveCount(0);

    await openCalendars(page);
    await expect(card(page)).toContainText('Not synced yet');
    await expect(card(page)).toContainText(
      'Google Calendar asked TalkQTE to wait. Sync can resume after 14:02.',
    );

    // The host syncs as soon as the wait ends.
    await page.clock.fastForward(125_000);
    await syncButton(page).click();
    await page.getByRole('button', { name: 'Notebook', exact: true }).click();
    await expect(agenda(page)).toContainText('Northwind Q4 launch readiness');
    await expect(agenda(page)).not.toContainText('loaded yet');
  });

  test('a failure that is not the wait keeps its alert during one', async ({
    page,
  }) => {
    await openApp(page, 'dcMode=connected&dcSyncLimited=true&dcSaveFails=true');
    await agenda(page)
      .getByRole('button', { name: 'Refresh calendar agenda' })
      .click();
    await expect(agenda(page)).toContainText('Sync can resume after 14:02.');
    await expect(agenda(page).getByRole('alert')).toContainText(
      'One or more calendar accounts could not sync.',
    );

    await openApp(page, 'dcMode=connected&dcSyncLimited=true&dcSaveFails=true');
    await openCalendars(page);
    await syncButton(page).click();
    await expect(card(page)).toContainText('Sync can resume after 14:02.');
    await expect(
      page
        .getByRole('region', { name: 'Connected calendars' })
        .getByRole('alert'),
    ).toContainText('Calendar settings could not be saved.');
  });

  test('calendars not loaded, with no wait or error, are not offered recent changes', async ({
    page,
  }) => {
    await openApp(page, 'dcMode=waitingRestart&dcWaitSeconds=-60');
    await expect(agenda(page)).toContainText('haven’t loaded yet.');
    await expect(agenda(page)).not.toContainText('recent changes');
    await expect(
      agenda(page).getByRole('button', { name: 'Sync now' }),
    ).toBeEnabled();
  });

  test('a refusal whose status cannot be read keeps the alert', async ({
    page,
  }) => {
    await openApp(
      page,
      'dcMode=connected&dcSyncLimited=true&dcStatusFails=true',
    );
    await openCalendars(page);
    await syncButton(page).click();
    await expect(
      page
        .getByRole('region', { name: 'Connected calendars' })
        .getByRole('alert'),
    ).toContainText('asked TalkQTE to wait');
  });

  for (const [name, query] of [
    ['ticked during a wait', 'dcMode=waiting&dcNoneTicked=true'],
    [
      'whose first sync is refused',
      'dcMode=connected&dcNoneTicked=true&dcSyncLimited=true',
    ],
  ])
    test(`a calendar ${name} is not loaded, though the account has synced`, async ({
      page,
    }) => {
      await openApp(page, query);
      await openCalendars(page);
      await expect(card(page)).toContainText(/Synced 13:5\d/);
      await card(page).getByRole('checkbox', { name: 'Primary' }).check();
      await expect(card(page)).toContainText('Meetings haven’t loaded yet');
      await page.getByRole('button', { name: 'Notebook', exact: true }).click();
      await expect(agenda(page)).toContainText(
        'Meetings from alex@northwind.example haven’t loaded yet. Sync can resume after 14:02.',
      );
      await expect(agenda(page)).toContainText('No meetings shown.');
      await expect(agenda(page)).not.toContainText('cached schedule');
    });

  test('with some calendars loaded, only the rest are called not loaded, in Notebook and the live glance', async ({
    page,
  }) => {
    const partly =
      'Some calendars from alex@northwind.example haven’t loaded yet. Sync can resume after 14:02.';
    await openApp(page, 'dcMode=waiting&processor');
    await openCalendars(page);
    await card(page).getByRole('checkbox', { name: 'Team PTO' }).check();
    await expect(card(page)).toContainText('Some calendars haven’t loaded yet');
    await page.getByRole('button', { name: 'Notebook', exact: true }).click();
    await expect(agenda(page)).toContainText(partly);
    await expect(agenda(page)).toContainText('Northwind Q4 launch readiness');
    // A day with nothing on it is not called free.
    await agenda(page).getByRole('button', { name: 'Next day' }).click();
    await expect(agenda(page)).toContainText('No meetings shown.');
    const glance = await openGlance(page);
    await expect(glance).toContainText(partly);
    await expect(glance).toContainText('Northwind Q4 launch readiness');
  });

  test('refresh leaves a waiting account alone and still syncs the healthy one', async ({
    page,
  }) => {
    await openApp(page, 'dcMode=waiting&dcAlso=microsoft&processor');
    const refreshed = () =>
      page.evaluate(() =>
        window
          .directCalendarTest!.calls()
          .filter((c) => c.cmd === 'direct_calendar_sync')
          .map((c) => c.args.accountId),
      );
    await agenda(page)
      .getByRole('button', { name: 'Refresh calendar agenda' })
      .click();
    await expect.poll(refreshed).toEqual(['acc-ms-work']);
    await expect(agenda(page)).toContainText('Updated 14:00');
    await expect(agenda(page).getByRole('alert')).toHaveCount(0);

    const glance = await openGlance(page);
    await glance.getByRole('button', { name: 'Refresh' }).click();
    await expect.poll(refreshed).toEqual(['acc-ms-work', 'acc-ms-work']);
    await expect(glance.getByRole('button', { name: 'Refresh' })).toBeEnabled();
    await expect(glance.getByRole('alert')).toHaveCount(0);
  });

  test('refresh is off while the only account waits, and stays on with Apple Calendar', async ({
    page,
  }) => {
    await openApp(page, 'dcMode=waiting&processor');
    const refresh = agenda(page).getByRole('button', {
      name: 'Refresh calendar agenda',
    });
    await expect(refresh).toBeDisabled();
    await page.evaluate(() =>
      window.calendarTest.emitAgenda({ agendaEnabled: true }),
    );
    await expect(refresh).toBeEnabled();
    await page.evaluate(() =>
      window.calendarTest.emitAgenda({ agendaEnabled: false }),
    );
    await expect(refresh).toBeDisabled();
    const glance = await openGlance(page);
    await expect(
      glance.getByRole('button', { name: 'Refresh' }),
    ).toBeDisabled();
  });

  test('an account with no calendar ticked is waiting, not cached or unloaded', async ({
    page,
  }) => {
    await openApp(page, 'dcMode=waitingRestart&dcNoneTicked=true');
    await expect(agenda(page)).toContainText('All calendars are hidden.');
    await expect(agenda(page)).not.toContainText('alex@northwind.example');
    await openCalendars(page);
    await expect(card(page)).toContainText('Waiting to sync');
    await expect(card(page)).toContainText('Sync can resume after 14:02.');
    await expect(card(page)).not.toContainText('loaded yet');
  });

  test('two accounts sharing one provider’s wait each show it', async ({
    page,
  }) => {
    await openApp(page, 'dcMode=waitingRestart&dcAlso=google');
    await openCalendars(page);
    for (const id of ['acc-google-work', 'acc-google-personal']) {
      await expect(card(page, id)).toContainText(
        'Google Calendar asked TalkQTE to wait. Sync can resume after 14:02.',
      );
      await expect(
        card(page, id).getByRole('button', { name: /^Sync .* now$/ }),
      ).toBeDisabled();
    }
  });

  test('a refresh the provider refuses is explained in Notebook without an alert', async ({
    page,
  }) => {
    await openApp(page, 'dcMode=connected&dcSyncLimited=true');
    await agenda(page)
      .getByRole('button', { name: 'Refresh calendar agenda' })
      .click();
    await expect(agenda(page)).toContainText('Sync can resume after 14:02.');
    await expect(agenda(page)).toContainText('Updated 14:00');
    await expect(agenda(page).getByRole('alert')).toHaveCount(0);
  });

  test('the live Schedule glance does not call an unloaded day finished', async ({
    page,
  }) => {
    await openApp(page, 'dcMode=waitingRestart&processor');
    const glance = await openGlance(page);
    await expect(glance).toContainText(
      'Meetings from alex@northwind.example haven’t loaded yet. Sync can resume after 14:02.',
    );
    await expect(glance).toContainText('No meetings shown.');
    await expect(glance).not.toContainText('No more meetings');
  });

  test('waiting messages fit and pass axe-core at 1280px and 390px', async ({
    page,
  }) => {
    await openApp(page, 'dcMode=waitingRestart');
    for (const width of [1280, 390]) {
      await page.setViewportSize({ width, height: 880 });
      for (const view of ['notebook', 'settings']) {
        if (view === 'settings') await openCalendars(page);
        else
          await page
            .getByRole('button', { name: 'Notebook', exact: true })
            .click();
        await expect(
          (view === 'settings' ? card(page) : agenda(page)).getByText(
            /Sync can resume after/,
          ),
        ).toBeVisible();
        expect(
          await page.evaluate(
            () =>
              document.documentElement.scrollWidth -
              document.documentElement.clientWidth,
          ),
        ).toBe(0);
        const axe = await new AxeBuilder({ page })
          .withTags(['wcag2a', 'wcag2aa', 'wcag21aa', 'wcag22aa'])
          .disableRules(['color-contrast'])
          .analyze();
        expect(axe.violations.map((v) => v.id)).toEqual([]);
      }
    }
  });
});
