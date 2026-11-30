import AxeBuilder from '@axe-core/playwright';
import { expect, test, type Page } from '@playwright/test';

async function openDirectApp(page: Page, query = '') {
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
  const sep = query ? (query.startsWith('?') ? query : `?${query}`) : '';
  const suffix = sep ? `${sep}&live&keys=set` : '?live&keys=set';
  await page.goto(`/${suffix}`);
  await page.waitForFunction(() => !!window.directCalendarTest);
}

async function axeViolations(page: Page) {
  const result = await new AxeBuilder({ page })
    .withTags(['wcag2a', 'wcag2aa', 'wcag21aa', 'wcag22aa'])
    .disableRules(['color-contrast'])
    .analyze();
  return result.violations.map(
    (v) =>
      `${v.id} (${v.impact}): ${v.nodes.map((n) => n.target.join(' ')).join(', ')}`,
  );
}

async function openCaptureSettings(page: Page) {
  await page.getByRole('button', { name: 'Settings', exact: true }).click();
  await page
    .getByRole('navigation', { name: 'Settings sections' })
    .getByRole('link', { name: 'Capture & prompts', exact: true })
    .click();
}

test('shows unconfigured Google and Microsoft sign-in as plainly unavailable, pointing macOS to Apple Calendar', async ({
  page,
}) => {
  for (const query of [
    'dcMode=unconfigured',
    'dcMode=unconfigured&platform=windows',
  ]) {
    const windows = query.includes('platform=windows');
    await openDirectApp(page, query);
    await openCaptureSettings(page);

    const directSection = page.getByRole('region', {
      name: 'Connected calendars',
    });
    await expect(directSection).toBeVisible();
    await expect(directSection).toContainText(
      'Connecting a calendar never starts audio capture or shares calendar data with AI cue models.',
    );
    await expect(directSection).toContainText(
      'Read-only schedule metadata only.',
    );
    // No build jargon for an ordinary person.
    await expect(directSection).not.toContainText(/configured/i);
    await expect(directSection).not.toContainText(/\bbuild\b/i);

    for (const [provider, name] of [
      ['google', 'Google Calendar'],
      ['microsoft', 'Microsoft Outlook'],
    ] as const) {
      const card = directSection.locator(
        `article[data-direct-provider="${provider}"]`,
      );
      await expect(card.locator('.dc-chip')).toHaveText('Not available yet');
      await expect(card).toContainText(
        `Signing in to ${name} isn’t available in this version of TalkQTE yet.`,
      );
      await expect(card).toContainText('Read-only.');
      await expect(card).not.toContainText('Cloud Console');
      const connect = card.getByRole('button', { name: `Connect ${name}` });
      await expect(connect).toBeDisabled();
      await expect(connect).toHaveAccessibleDescription(
        `Signing in to ${name} isn’t available in this version of TalkQTE yet.`,
      );
      // A settled, quiet control rather than a faded primary button.
      await expect(connect).toHaveClass(/secondary-button/);
      await expect(connect).not.toHaveClass(/primary-button/);
      await expect(connect).toHaveCSS('opacity', '1');
      await expect(connect).toHaveCSS('cursor', 'default');
    }

    const alternative = directSection.getByRole('note');
    if (windows) {
      await expect(alternative).toHaveCount(0);
      await expect(directSection).not.toContainText('macOS Calendar');
    } else {
      await expect(alternative).toContainText(
        'You can still see upcoming meetings.',
      );
      await expect(alternative).toContainText(
        'Use macOS Calendar for upcoming meetings',
      );
      await alternative
        .getByRole('button', { name: 'Go to the macOS Calendar option' })
        .click();
      await expect(
        page.getByRole('checkbox', {
          name: 'Use macOS Calendar for upcoming meetings',
        }),
      ).toBeFocused();
    }
    expect(await axeViolations(page)).toEqual([]);
  }
});

test('a configured provider keeps its primary Connect button and no unavailable note', async ({
  page,
}) => {
  await openDirectApp(page, 'dcMode=readyEmpty');
  await openCaptureSettings(page);
  const directSection = page.getByRole('region', {
    name: 'Connected calendars',
  });
  for (const name of ['Google Calendar', 'Microsoft Outlook']) {
    const connect = directSection.getByRole('button', {
      name: `Connect ${name}`,
    });
    await expect(connect).toBeEnabled();
    await expect(connect).toHaveClass(/primary-button/);
  }
  await expect(directSection.locator('.dc-chip').first()).toHaveText(
    'Ready to connect',
  );
  await expect(directSection.getByRole('note')).toHaveCount(0);
  await expect(directSection).not.toContainText('isn’t available');
});

test('supports browser PKCE connect/cancel, multiple Google & Microsoft accounts, explicit calendar selection with 10-calendar cap, and merged Notebook Home preparation with zero capture/model sharing', async ({
  page,
}) => {
  // 1) PKCE waiting state + Cancel sign-in
  await openDirectApp(
    page,
    'dcMode=readyEmpty&dcHoldConnect=true&platform=windows',
  );
  // Even on Windows (no Apple Calendar), Notebook Home offers Connect calendars when configured.
  const optIn = page.getByRole('region', { name: 'Calendar agenda' });
  await expect(optIn).toBeVisible();
  await optIn.getByRole('button', { name: 'Connect calendars' }).click();

  const directSection = page.getByRole('region', {
    name: 'Connected calendars',
  });
  await directSection
    .getByRole('button', { name: 'Connect Google Calendar' })
    .click();
  await expect(directSection).toContainText(
    'Waiting for Google Calendar sign-in in your browser…',
  );
  await expect(
    directSection.getByRole('button', { name: 'Connect Microsoft Outlook' }),
  ).toBeDisabled();

  await directSection.getByRole('button', { name: 'Cancel sign-in' }).click();
  await expect(directSection).not.toContainText(
    'Waiting for Google Calendar sign-in in your browser…',
  );
  const cancelCalls = await page.evaluate(() =>
    window.directCalendarTest!.calls().map((c) => c.cmd),
  );
  expect(cancelCalls).toContain('direct_calendar_cancel_connect');

  // 2) Connect multiple accounts (2 Google + 1 Microsoft) and inspect merged agenda
  await openDirectApp(page, 'dcMode=readyEmpty');
  await openCaptureSettings(page);

  await directSection
    .getByRole('button', { name: 'Connect Google Calendar' })
    .click();
  await expect(directSection).toContainText('alex@northwind.example');
  await directSection
    .getByRole('button', { name: 'Add another Google account' })
    .click();
  await expect(directSection).toContainText('alex.studio@harbor.example');
  await directSection
    .getByRole('button', { name: 'Connect Microsoft Outlook' })
    .click();
  await expect(directSection).toContainText('alex@solstice-ops.example');
  await expect(directSection).toContainText('3 of 8 accounts');

  // Explicit calendar selection saves locally with NO automatic direct_calendar_sync
  const googleWorkCard = directSection.locator(
    'article[data-account-id="acc-google-work"]',
  );
  const callsBeforeToggle = await page.evaluate(
    () => window.directCalendarTest!.calls().length,
  );
  await googleWorkCard.getByRole('checkbox', { name: 'Team PTO' }).check();
  await expect(googleWorkCard).toContainText(
    'Calendar selection saved locally without a network call.',
  );
  const callsAfterToggle = await page.evaluate(
    (idx) => window.directCalendarTest!.calls().slice(idx),
    callsBeforeToggle,
  );
  expect(callsAfterToggle.map((c) => c.cmd)).toEqual([
    'direct_calendar_select',
  ]);

  // Explicit Sync now triggers direct_calendar_sync
  await googleWorkCard.getByRole('button', { name: 'Sync now' }).click();
  const callsAfterSync = await page.evaluate(
    (idx) => window.directCalendarTest!.calls().slice(idx),
    callsBeforeToggle,
  );
  expect(callsAfterSync.map((c) => c.cmd)).toEqual([
    'direct_calendar_select',
    'direct_calendar_sync',
  ]);

  // Ongoing auto-sync starts off by default; opting in calls direct_calendar_set_auto_sync and shows next sync time
  const autoSyncToggle = googleWorkCard.getByRole('checkbox', {
    name: /Keep calendar synced automatically/i,
  });
  await expect(autoSyncToggle).not.toBeChecked();
  await autoSyncToggle.check();
  await expect(autoSyncToggle).toBeChecked();
  await expect(googleWorkCard).toContainText('Auto-sync on · next check at');
  await expect(googleWorkCard).toContainText('Next sync');
  const autoSyncCalls = await page.evaluate(() =>
    window.directCalendarTest!.calls(),
  );
  expect(
    autoSyncCalls.some(
      (c) =>
        c.cmd === 'direct_calendar_set_auto_sync' &&
        c.args.accountId === 'acc-google-work' &&
        c.args.enabled === true,
    ),
  ).toBe(true);
  await autoSyncToggle.uncheck();
  await expect(autoSyncToggle).not.toBeChecked();

  // Return to Notebook Home: merged agenda works even while Apple Calendar is OFF!
  await page.getByRole('button', { name: 'Notebook', exact: true }).click();
  const agenda = page.getByRole('region', { name: 'Calendar agenda' });
  await expect(agenda).toBeVisible();
  await expect(agenda).toContainText('Google Calendar & Microsoft Outlook');
  await expect(agenda).toContainText('Northwind Q4 launch readiness');
  await expect(agenda).toContainText('Solstice partner architecture review');
  await expect(agenda).toContainText('Harbor Studio mentorship chat');
  // Exclusive all-day end.date (today -> tomorrow) appears on Today...
  await expect(agenda).toContainText('Harbor release freeze');
  // ...and does NOT spill onto Tomorrow!
  await agenda.getByRole('button', { name: 'Next day' }).click();
  await expect(agenda).toContainText('Quarterly board materials check');
  await expect(agenda).not.toContainText('Harbor release freeze');
  await expect(agenda).not.toContainText(
    'Flight to Harbor Summit (unselected)',
  );

  // Back to Today -> prepare a Google Calendar meeting locally (zero capture or prior-note automation)
  await agenda.getByRole('button', { name: 'Today', exact: true }).click();
  await agenda
    .getByRole('button', { name: /Northwind Q4 launch readiness/ })
    .click();
  await expect(
    page.getByRole('textbox', { name: 'Meeting title' }),
  ).toHaveValue('Northwind Q4 launch readiness');
  await expect(page.locator('.calendar-meeting-title')).toContainText(
    'Prepared from Google Calendar',
  );
  expect(await page.evaluate(() => window.captureTest.liveStarts)).toEqual([]);

  // Capture pre-disconnect snapshot AND start a held Sync now that captures
  // the pre-disconnect lower-revision reply before disconnect finishes.
  const preDisconnectSnapshot = await page.evaluate(() =>
    window.directCalendarTest!.status(),
  );

  await openCaptureSettings(page);
  await page.evaluate(() => window.directCalendarTest!.holdNextSync());
  await googleWorkCard.getByRole('button', { name: 'Sync now' }).click();

  // Disconnect alex@northwind.example while sync is held -> retires prepared title & removes events
  await googleWorkCard.getByRole('button', { name: 'Disconnect…' }).click();
  await googleWorkCard
    .getByRole('button', { name: 'Disconnect account' })
    .click();
  await expect(googleWorkCard).toHaveCount(0);

  // Release the held pre-disconnect sync reply, emit stale lower-revision event,
  // and emit foreign-lifetime higher-revision event -> ALL THREE must be ignored!
  await page.evaluate(async (stale) => {
    window.directCalendarTest!.releaseHeldSync();
    await window.directCalendarTest!.pushStatus(stale);
    await window.directCalendarTest!.pushStatus({
      ...stale,
      lifetime: 'foreign-host-lifetime',
      revision: 999,
    });
  }, preDisconnectSnapshot);
  await expect(googleWorkCard).toHaveCount(0);

  await page.getByRole('button', { name: 'Notebook', exact: true }).click();
  await expect(
    page.getByRole('textbox', { name: 'Meeting title' }),
  ).toHaveCount(0);
  await expect(agenda).not.toContainText('Northwind Q4 launch readiness');
  await expect(agenda).toContainText('Solstice partner architecture review');
});

test('fail-closed mergeAgendaEvents excludes orphan/mismatched/removed/disconnectFailed events and avoids delimiter collisions in directOccurrenceKey', async ({
  page,
}) => {
  await openDirectApp(page, 'dcMode=collision');

  const agenda = page.getByRole('region', { name: 'Calendar agenda' });
  await expect(agenda).toBeVisible();

  // Both opaque colon-delimited events render independently without colliding
  const eventABtn = agenda.getByRole('button', {
    name: /Colon collision event A/,
  });
  const eventBBtn = agenda.getByRole('button', {
    name: /Colon collision event B/,
  });
  await expect(eventABtn).toBeVisible();
  await expect(eventBBtn).toBeVisible();

  // Fail-closed filtering excludes absent account, mismatched provider,
  // removed calendar, unselected calendar, and disconnectFailed account
  await expect(agenda).not.toContainText('Leaked absent-account event');
  await expect(agenda).not.toContainText('Leaked mismatched-provider event');
  await expect(agenda).not.toContainText('Leaked removed-calendar event');
  await expect(agenda).not.toContainText('Leaked unselected-calendar event');
  await expect(agenda).not.toContainText('Leaked disconnect-failed event');

  // Preparing (calendarId: "cal:a", id: "evt") marks ONLY Event A prepared, NOT Event B ("cal", "a:evt")
  await eventABtn.click();
  await expect(eventABtn).toHaveAttribute('aria-pressed', 'true');
  await expect(eventBBtn).toHaveAttribute('aria-pressed', 'false');
  await expect(
    page.getByRole('textbox', { name: 'Meeting title' }),
  ).toHaveValue('Colon collision event A');

  // Removing calendar "cal:a" from account.calendars excludes Event A and retires its prepared title
  await page.evaluate(async () => {
    const current = window.directCalendarTest!.status();
    await window.directCalendarTest!.pushStatus({
      ...current,
      revision: current.revision + 1,
      accounts: current.accounts.map((acc) =>
        acc.id === 'acc-colon'
          ? {
              ...acc,
              calendars: acc.calendars.filter((c) => c.id !== 'cal:a'),
            }
          : acc,
      ),
    });
  });
  await expect(eventABtn).toHaveCount(0);
  await expect(eventBBtn).toBeVisible();
  await expect(
    page.getByRole('textbox', { name: 'Meeting title' }),
  ).toHaveCount(0);
});

test('tracks per-account busy state independently across concurrent held syncs on two accounts', async ({
  page,
}) => {
  await openDirectApp(page, 'dcMode=connected');
  await openCaptureSettings(page);

  const cardA = page.locator('article[data-account-id="acc-google-work"]');
  const cardB = page.locator('article[data-account-id="acc-ms-work"]');
  const syncA = cardA.getByRole('button', { name: 'Sync now' });
  const syncB = cardB.getByRole('button', { name: 'Sync now' });

  await page.evaluate(() => {
    window.directCalendarTest!.holdSyncForAccount('acc-google-work');
    window.directCalendarTest!.holdSyncForAccount('acc-ms-work');
  });

  // Start held sync on Account A -> A busy, B still enabled
  await syncA.click();
  await expect(syncA).toBeDisabled();
  await expect(syncB).toBeEnabled();

  // Start held sync on Account B -> BOTH A and B remain busy simultaneously
  await syncB.click();
  await expect(syncA).toBeDisabled();
  await expect(syncB).toBeDisabled();

  // Release Account A only -> A finishes and re-enables while B stays busy!
  await page.evaluate(() =>
    window.directCalendarTest!.releaseHeldSyncForAccount('acc-google-work'),
  );
  await expect(syncA).toBeEnabled();
  await expect(syncB).toBeDisabled();

  // Release Account B -> B finishes cleanly too
  await page.evaluate(() =>
    window.directCalendarTest!.releaseHeldSyncForAccount('acc-ms-work'),
  );
  await expect(syncB).toBeEnabled();
});

test('enforces 10-calendar per-account selection cap honestly', async ({
  page,
}) => {
  await openDirectApp(page, 'dcMode=cap10');
  await openCaptureSettings(page);

  const card = page.locator('article[data-account-id="acc-cap-google"]');
  await expect(card).toContainText('10 of 10 selected');
  await expect(card).toContainText(
    'Maximum of 10 selected calendars reached for this account.',
  );
  await expect(
    card.getByRole('checkbox', { name: 'Fictional Calendar 11' }),
  ).toBeDisabled();
  // Unchecking one immediately unlocks calendar 11
  await card.getByRole('checkbox', { name: 'Fictional Calendar 10' }).uncheck();
  await expect(
    card.getByRole('checkbox', { name: 'Fictional Calendar 11' }),
  ).toBeEnabled();
});

test('surfaces honest stale/resultsLimited, reconnectRequired preserving selections, and disconnectFailed recovery states', async ({
  page,
}) => {
  await openDirectApp(page, 'dcMode=issues');

  // Notebook Home alerts for reconnectRequired, disconnectFailed, and resultsLimited
  const agenda = page.getByRole('region', { name: 'Calendar agenda' });
  await expect(agenda).toContainText(
    'Microsoft Outlook (alex@solstice-ops.example) needs reconnection.',
  );
  await expect(agenda).toContainText(
    'Could not finish disconnecting alex.studio@harbor.example.',
  );
  await expect(agenda).toContainText(
    'Results limited on alex@northwind.example',
  );

  // Open Settings via Reconnect in Settings action
  await agenda.getByRole('button', { name: 'Reconnect in Settings' }).click();

  const limitedCard = page.locator(
    'article[data-account-id="acc-google-work"]',
  );
  await expect(limitedCard).toContainText('Stale · results limited');
  await expect(limitedCard).toContainText('Next allowed sync');
  await expect(limitedCard).toContainText(
    'Update refused — calendar limit reached (prior cache retained)',
  );

  // Reconnect Microsoft account preserves existing selected calendars & keeps new calendar unselected
  const reconnectCard = page.locator('article[data-account-id="acc-ms-work"]');
  await expect(reconnectCard).toContainText('Reconnect required');
  await expect(
    reconnectCard.getByRole('checkbox', {
      name: /Keep calendar synced automatically/i,
    }),
  ).toBeDisabled();
  await reconnectCard
    .getByRole('button', { name: 'Reconnect Microsoft Outlook' })
    .click();
  await expect(reconnectCard).toHaveAttribute('data-account-state', 'ready');
  await expect(
    reconnectCard.getByRole('checkbox', { name: 'Calendar', exact: true }),
  ).toBeChecked();
  await expect(
    reconnectCard.getByRole('checkbox', { name: 'Shared Operations (new)' }),
  ).not.toBeChecked();

  // Retry disconnect on disconnectFailed card clears it cleanly
  const failCard = page.locator(
    'article[data-account-id="acc-google-personal"]',
  );
  await expect(failCard).toContainText('Disconnect failed');
  await failCard.getByRole('button', { name: 'Retry disconnect' }).click();
  await expect(failCard).toHaveCount(0);
});

test('direct calendar Settings and merged Notebook Home pass axe-core with zero horizontal overflow at 1280px and 390px', async ({
  page,
}) => {
  await openDirectApp(page, 'dcMode=connected');

  for (const width of [1280, 390]) {
    await page.setViewportSize({ width, height: 880 });

    await page.getByRole('button', { name: 'Notebook', exact: true }).click();
    await expect(
      page.getByRole('region', { name: 'Calendar agenda' }),
    ).toBeVisible();
    expect(
      await page.evaluate(
        () =>
          document.documentElement.scrollWidth -
          document.documentElement.clientWidth,
      ),
    ).toBe(0);
    expect(await axeViolations(page)).toEqual([]);

    await openCaptureSettings(page);
    await expect(
      page.getByRole('region', { name: 'Connected calendars' }),
    ).toBeVisible();
    expect(
      await page.evaluate(
        () =>
          document.documentElement.scrollWidth -
          document.documentElement.clientWidth,
      ),
    ).toBe(0);
    expect(await axeViolations(page)).toEqual([]);
  }
});
