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

function directSection(page: Page) {
  return page.getByRole('region', { name: 'Connected calendars' });
}

function providerCard(page: Page, provider: 'google' | 'microsoft') {
  return directSection(page).locator(
    `article[data-direct-provider="${provider}"]`,
  );
}

test('with no calendar client ID, Settings shows one plain line and no provider cards', async ({
  page,
}) => {
  for (const query of [
    'dcMode=unconfigured',
    'dcMode=unconfigured&platform=windows',
  ]) {
    const windows = query.includes('platform=windows');
    await openDirectApp(page, query);
    await openCaptureSettings(page);

    const section = directSection(page);
    await expect(section).toBeVisible();
    await expect(section.locator('article[data-direct-provider]')).toHaveCount(
      0,
    );
    await expect(
      section.getByRole('button', { name: /^Connect / }),
    ).toHaveCount(0);
    await expect(section).not.toContainText('Not available yet');
    await expect(section).not.toContainText(/\bbuild\b/i);
    const line = section.getByRole('note');
    await expect(line).toContainText(
      'Calendar sign-in isn’t available in this version of TalkQTE yet.',
    );
    if (windows) {
      await expect(line).not.toContainText('Apple Calendar');
      await expect(line.getByRole('button')).toHaveCount(0);
    } else {
      await expect(line).toContainText(
        'Apple Calendar can include your Google and Outlook calendars; nothing is uploaded.',
      );
      await line
        .getByRole('button', { name: 'Go to the Apple Calendar option' })
        .click();
      await expect(
        page.getByRole('checkbox', {
          name: 'Use Apple Calendar for upcoming meetings',
        }),
      ).toBeFocused();
    }
    expect(await axeViolations(page)).toEqual([]);
  }
});

test('with only Google configured, Outlook is hidden everywhere it would be offered', async ({
  page,
}) => {
  await openDirectApp(page, 'dcMode=readyEmpty&dcConfigured=google');
  const agendaOptIn = page.getByRole('region', {
    name: 'Apple Calendar agenda',
  });
  await expect(agendaOptIn).toContainText(
    'Connect Google Calendar directly, or see upcoming Apple Calendar meetings',
  );
  await expect(agendaOptIn).not.toContainText(/Outlook|Microsoft/);

  await openCaptureSettings(page);
  const section = directSection(page);
  await expect(section).toContainText(
    'Sign in to Google Calendar in your browser with read-only access.',
  );
  await expect(section).toContainText(
    'TalkQTE reads titles, times and meeting links, and attendees only for a meeting you prepare; never descriptions.',
  );
  await expect(section).not.toContainText(/Outlook|Microsoft/);
  await expect(section.locator('article[data-direct-provider]')).toHaveCount(1);
  await expect(providerCard(page, 'microsoft')).toHaveCount(0);
  const connect = providerCard(page, 'google').getByRole('button', {
    name: 'Connect Google Calendar',
  });
  await expect(connect).toBeEnabled();
  await expect(connect).toHaveClass(/primary-button/);
  await expect(section.getByRole('note')).toHaveCount(0);
  await expect(
    page.getByText(
      'For direct Google Calendar accounts, use Connected calendars above.',
    ),
  ).toBeAttached();
  expect(await axeViolations(page)).toEqual([]);

  // Windows (no Apple Calendar): the Notebook Home prompt names Google only.
  await openDirectApp(
    page,
    'dcMode=readyEmpty&dcConfigured=google&platform=windows',
  );
  const optIn = page.getByRole('region', { name: 'Calendar agenda' });
  await expect(optIn).toContainText(
    'Connect Google Calendar directly to see upcoming meetings before you start.',
  );
  await expect(optIn).not.toContainText(/Outlook|Microsoft/);
});

test('with both configured, both provider cards are offered as before', async ({
  page,
}) => {
  await openDirectApp(page, 'dcMode=readyEmpty');
  await expect(
    page.getByRole('region', { name: 'Apple Calendar agenda' }),
  ).toContainText('Connect Google Calendar or Microsoft Outlook directly');
  await openCaptureSettings(page);
  const section = directSection(page);
  await expect(section).toContainText(
    'Sign in to Google Calendar or Microsoft Outlook in your browser',
  );
  for (const name of ['Google Calendar', 'Microsoft Outlook']) {
    const connect = section.getByRole('button', { name: `Connect ${name}` });
    await expect(connect).toBeEnabled();
    await expect(connect).toHaveClass(/primary-button/);
  }
  await expect(section.locator('.dc-chip').first()).toHaveText(
    'Ready to connect',
  );
  await expect(section.getByRole('note')).toHaveCount(0);
});

test('a stored Outlook account stays listed and removable when Outlook is hidden', async ({
  page,
}) => {
  await openDirectApp(
    page,
    'dcMode=connected&dcConfigured=google&dcAccountState=reconnectRequired',
  );
  await openCaptureSettings(page);
  const section = directSection(page);
  await expect(providerCard(page, 'microsoft')).toHaveCount(0);
  const outlook = section.locator('article[data-account-provider="microsoft"]');
  await expect(outlook).toHaveCount(1);
  await expect(outlook).toContainText(
    'Signing in to Microsoft Outlook again isn’t available in this version of TalkQTE.',
  );
  await expect(
    outlook.getByRole('button', { name: 'Reconnect Microsoft Outlook' }),
  ).toHaveCount(0);
  // The Google account, whose provider is configured, can still reconnect.
  await expect(
    section
      .locator('article[data-account-provider="google"]')
      .first()
      .getByRole('button', { name: 'Reconnect Google Calendar' }),
  ).toBeEnabled();

  await outlook.getByRole('button', { name: 'Disconnect…' }).click();
  await outlook.getByRole('button', { name: 'Disconnect account' }).click();
  await expect(
    section.locator('article[data-account-provider="microsoft"]'),
  ).toHaveCount(0);
});

test('supports browser PKCE connect/cancel, multiple Google & Microsoft accounts, explicit calendar selection with 10-calendar cap, and merged Notebook Home preparation with zero capture/model sharing', async ({
  page,
}) => {
  // 1) PKCE waiting state + Cancel sign-in
  await openDirectApp(
    page,
    'dcMode=readyEmpty&dcHoldConnect=true&platform=windows',
  );
  // Even on Windows (no Apple Calendar), Notebook Home offers Connect when
  // configured; with two providers it says "a calendar" rather than both.
  const optIn = page.getByRole('region', { name: 'Calendar agenda' });
  await expect(optIn).toBeVisible();
  await optIn.getByRole('button', { name: 'Connect a calendar' }).click();

  const directSection = page.getByRole('region', {
    name: 'Connected calendars',
  });
  await directSection
    .getByRole('button', { name: 'Connect Google Calendar' })
    .click();
  await expect(directSection).toContainText(
    'Waiting for Google Calendar sign-in in your browser…',
  );
  await expect(directSection).toContainText(
    'Sign-in tokens stay in Windows Credential Manager.',
  );
  await expect(directSection).not.toContainText('Keychain');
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
  await expect(directSection.locator('article[data-account-id]')).toHaveCount(
    3,
  );
  // No account counters when no limit is reached.
  await expect(directSection).not.toContainText('of 8 accounts');

  // Ticking a calendar saves it and the host fetches it at once: no Sync
  // now step, no opt-in, and no counters while under the limit.
  const googleWorkCard = directSection.locator(
    'article[data-account-id="acc-google-work"]',
  );
  const callsBeforeToggle = await page.evaluate(
    () => window.directCalendarTest!.calls().length,
  );
  await googleWorkCard.getByRole('checkbox', { name: 'Team PTO' }).check();
  await expect(googleWorkCard.locator('.dc-account-sub')).toContainText(
    /Synced \d/,
  );
  const callsAfterToggle = await page.evaluate(
    (idx) => window.directCalendarTest!.calls().slice(idx),
    callsBeforeToggle,
  );
  expect(callsAfterToggle.map((c) => c.cmd)).toEqual([
    'direct_calendar_select',
  ]);
  for (const gone of [
    'Press Sync now',
    'Next sync',
    'Keep calendar synced automatically',
    'Resets to off',
    'selected (max',
    'of 10 selected',
  ])
    await expect(googleWorkCard).not.toContainText(gone);
  await expect(
    googleWorkCard.getByRole('checkbox', {
      name: /Keep calendar synced automatically/i,
    }),
  ).toHaveCount(0);

  // The quiet refresh icon still syncs on request.
  await googleWorkCard.getByRole('button', { name: /^Sync .* now$/ }).click();
  const callsAfterSync = await page.evaluate(
    (idx) => window.directCalendarTest!.calls().slice(idx),
    callsBeforeToggle,
  );
  expect(callsAfterSync.map((c) => c.cmd)).toEqual([
    'direct_calendar_select',
    'direct_calendar_sync',
  ]);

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
  await googleWorkCard.getByRole('button', { name: /^Sync .* now$/ }).click();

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
  const syncA = cardA.getByRole('button', { name: /^Sync .* now$/ });
  const syncB = cardB.getByRole('button', { name: /^Sync .* now$/ });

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
  await expect(card).toContainText(
    'That’s the most for one account (10). Untick one to choose another.',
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
  await expect(limitedCard).toContainText(
    'Update refused — calendar limit reached (prior cache retained)',
  );

  // Reconnect Microsoft account preserves existing selected calendars & keeps new calendar unselected
  const reconnectCard = page.locator('article[data-account-id="acc-ms-work"]');
  await expect(reconnectCard).toContainText('Reconnect required');
  // A card that needs reconnecting offers Reconnect, not a sync button.
  await expect(
    reconnectCard.getByRole('button', { name: /^Sync .* now$/ }),
  ).toHaveCount(0);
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

test('a calendar limit reached before anything loaded does not claim an earlier schedule', async ({
  page,
}) => {
  await openDirectApp(page, 'dcMode=issues&dcNoneLoaded=true');
  const agenda = page.getByRole('region', { name: 'Calendar agenda' });
  await expect(agenda).toContainText(
    'Results limited on alex@northwind.example: calendar cap exceeded, so the update was refused and no meetings have loaded.',
  );
  await expect(agenda).not.toContainText('retained');

  await openCaptureSettings(page);
  const card = page.locator('article[data-account-id="acc-google-work"]');
  await expect(card).toContainText('Update refused — calendar limit reached');
  await expect(card).not.toContainText('retained');
});

test('ticking a calendar that reaches the limit says it has not loaded, not that the schedule is simply kept', async ({
  page,
}) => {
  await openDirectApp(page, 'dcMode=connected&dcOverLimit=true');
  await openCaptureSettings(page);
  const card = page.locator('article[data-account-id="acc-google-work"]');
  await card.getByRole('checkbox', { name: 'Team PTO' }).check();
  await expect(card).toContainText(
    'Update refused — calendar limit reached (some calendars haven’t loaded)',
  );
  await expect(card).not.toContainText('retained');

  await page.getByRole('button', { name: 'Notebook', exact: true }).click();
  const agenda = page.getByRole('region', { name: 'Calendar agenda' });
  await expect(agenda).toContainText(
    'Results limited on alex@northwind.example: calendar cap exceeded, so the update was refused and some calendars have not loaded.',
  );
  await expect(agenda).not.toContainText('retained');
  // What had loaded is still shown.
  await expect(agenda).toContainText('Northwind Q4 launch readiness');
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

test('a refused Google sign-in shows Google\u2019s reason on the card with Retry, not invalid data', async ({
  page,
}) => {
  await openDirectApp(page, 'dcMode=readyEmpty&dcConnectRefusal=once');
  await openCaptureSettings(page);
  const section = page.getByRole('region', { name: 'Connected calendars' });
  const google = section.locator('article[data-direct-provider="google"]');
  await google.getByRole('button', { name: 'Connect Google Calendar' }).click();

  await expect(google.locator('.dc-chip').first()).toHaveText('Sign-in failed');
  await expect(google.getByRole('alert')).toHaveText(
    'Google refused the sign-in: this version of TalkQTE is missing the client secret Google needs (invalid_request). Nothing was connected; a TalkQTE update fixes this.',
  );
  await expect(section).not.toContainText('invalid data');
  await expect(google).not.toContainText('Ready to connect');

  // Retry signs in again; success clears the failure.
  await google
    .getByRole('button', { name: 'Retry Google Calendar sign-in' })
    .click();
  await expect(google.getByRole('alert')).toHaveCount(0);
  await expect(google.locator('.dc-chip').first()).toHaveText('1 account');
});

test('right after connecting Google, Home shows its events and names Google as the source', async ({
  page,
}) => {
  await openDirectApp(page, 'dcMode=readyEmpty&dcConfigured=google');
  await openCaptureSettings(page);
  const section = page.getByRole('region', { name: 'Connected calendars' });
  await section
    .getByRole('button', { name: 'Connect Google Calendar' })
    .click();
  await expect(
    section.locator('article[data-account-id="acc-google-work"]'),
  ).toBeVisible();
  await page.getByRole('button', { name: 'Notebook', exact: true }).click();
  const agenda = page.getByRole('region', { name: 'Calendar agenda' });
  await expect(agenda).toContainText('Northwind Q4 launch readiness');
  await expect(agenda).toContainText(/Google Calendar · Updated/);
  await expect(agenda).not.toContainText('Apple Calendar');
});

test('coming back to TalkQTE syncs accounts not synced in the last five minutes', async ({
  page,
}) => {
  await openDirectApp(page, 'dcMode=connected');
  // Wait for the initial status read so useRecheckOnReturn is enabled before
  // dispatching the window focus event.
  await expect(
    page.getByRole('region', { name: 'Calendar agenda' }),
  ).toContainText('Northwind Q4 launch readiness');
  const before = await page.evaluate(
    () => window.directCalendarTest!.calls().length,
  );
  await page.evaluate(() => window.dispatchEvent(new Event('focus')));
  await expect
    .poll(async () =>
      page.evaluate(
        (idx) =>
          window
            .directCalendarTest!.calls()
            .slice(idx)
            .filter((c) => c.cmd === 'direct_calendar_sync')
            .map((c) => c.args.accountId),
        before,
      ),
    )
    // The Outlook account was synced six minutes ago; the Google one four.
    .toEqual(['acc-ms-work']);
});
