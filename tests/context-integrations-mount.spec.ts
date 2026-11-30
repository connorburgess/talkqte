import AxeBuilder from '@axe-core/playwright';
import { expect, test, type Page } from '@playwright/test';

async function openMountedApp(page: Page, query = '') {
  await page.route(/:\d+\/(\?.*)?$/, async (route) => {
    if (route.request().resourceType() !== 'document') return route.continue();
    const response = await route.fetch();
    await route.fulfill({
      response,
      body: (await response.text()).replace(
        '/src/main.tsx',
        '/tests/fixtures/native-fireflies-host.ts',
      ),
    });
  });
  const sep = query ? (query.startsWith('?') ? query : `?${query}`) : '';
  const suffix = sep ? `${sep}&keys=set` : '?keys=set';
  await page.goto(`/${suffix}`);
  await page.waitForFunction(() => !!window.firefliesHostTest);
}

async function axeViolations(page: Page) {
  const result = await new AxeBuilder({ page })
    .withTags([
      'wcag2a',
      'wcag2aa',
      'wcag21a',
      'wcag21aa',
      'wcag22aa',
      'best-practice',
    ])
    .disableRules(['color-contrast'])
    .analyze();
  return result.violations.map(
    (v) =>
      `${v.id} (${v.impact}): ${v.nodes.map((n) => n.target.join(' ')).join(', ')}`,
  );
}

test('Settings -> Integrations preserves Granola disabled, distinguishes saved key from verified identity, and wires only the 7 Fireflies commands', async ({
  page,
}) => {
  await openMountedApp(page, 'ffMode=restartSaved');

  await page.getByRole('button', { name: 'Settings', exact: true }).click();
  await page.getByRole('link', { name: 'Integrations', exact: true }).click();

  // Granola stays strictly unactivated even while Fireflies native host is wired
  const granolaCard = page.locator('article[data-provider="granola"]');
  await expect(granolaCard).toContainText(
    'Granola continual sync is not activated yet',
  );
  await expect(granolaCard).not.toContainText('Bounded 7-command host slice');
  await expect(
    granolaCard.getByRole('switch', {
      name: /Opt-in continual local archive sync \(Granola\)/i,
    }),
  ).toBeDisabled();

  // Fireflies restart-paused state: zero automatic connect/sync calls on mount!
  const initialCalls = await page.evaluate(() =>
    window.firefliesHostTest!.calls().map((c) => c.cmd),
  );
  expect(initialCalls.every((c) => c === 'fireflies_status')).toBe(true);

  const firefliesCard = page.locator('article[data-provider="fireflies"]');
  await expect(firefliesCard).toContainText(
    'Saved key present — paused after restart (zero credential reads)',
  );
  // Sync controls remain disabled until explicit reconnect verifies identity
  await expect(
    firefliesCard.getByRole('button', { name: 'Check now' }),
  ).toBeDisabled();

  // Explicit reconnect using saved Keychain key sends apiKey: null and starts paused
  await firefliesCard
    .getByRole('button', { name: 'Reconnect using saved Keychain key' })
    .click();
  await expect(firefliesCard).toHaveAttribute('data-sync-state', 'paused');
  await expect(
    firefliesCard.getByRole('button', { name: 'Check now' }),
  ).toBeEnabled();

  const afterConnect = await page.evaluate(() =>
    window.firefliesHostTest!.calls(),
  );
  expect(
    afterConnect.some(
      (c) =>
        c.cmd === 'fireflies_connect' &&
        c.args.apiKey === null &&
        c.args.selection === 'OwnedMeetings' &&
        c.args.dateWindow === 'Last30CreationDays',
    ),
  ).toBe(true);

  // Check now -> fetching (pause is Stop, no separate Stop scan button)
  await firefliesCard.getByRole('button', { name: 'Check now' }).click();
  await expect(firefliesCard).toHaveAttribute('data-sync-state', 'fetching');
  await expect(
    firefliesCard.getByRole('button', { name: 'Stop scan' }),
  ).toHaveCount(0);
  await firefliesCard.getByRole('button', { name: 'Pause sync' }).click();
  await expect(firefliesCard).toHaveAttribute('data-sync-state', 'paused');

  // Delete local archive stays visibly disabled in bounded 7-command slice
  await expect(
    firefliesCard.getByRole('button', {
      name: 'Delete local Fireflies archive (not wired yet)',
    }),
  ).toBeDisabled();

  // Disconnect keeps retained metadata count intact
  await firefliesCard.getByRole('button', { name: 'Disconnect…' }).click();
  await firefliesCard
    .getByRole('button', { name: 'Disconnect Fireflies' })
    .click();
  await expect(firefliesCard).toHaveAttribute(
    'data-sync-state',
    'disconnected',
  );
  await expect(firefliesCard).toContainText('30 canonical meetings');
});

test('non-macOS platform shows credential store unavailable before network without connect form', async ({
  page,
}) => {
  await openMountedApp(page, 'ffMode=unsupportedPlatform');

  await page.getByRole('button', { name: 'Settings', exact: true }).click();
  await page.getByRole('link', { name: 'Integrations', exact: true }).click();

  const firefliesCard = page.locator('article[data-provider="fireflies"]');
  await expect(firefliesCard).toContainText(
    'Credential storage unavailable on this platform',
  );
  await expect(firefliesCard.getByLabel('Fireflies API key')).toHaveCount(0);
});

test('Prior context link opens Meetings -> Imported context with snapshot pagination and stale-snapshot recovery', async ({
  page,
}) => {
  await openMountedApp(page, 'ffMode=restartSaved&ffTotal=30');

  // Open Prior context in Notebook and use quiet link to Meetings -> Imported context
  await page.getByText('Prior context', { exact: true }).click();
  await page.getByRole('button', { name: 'Browse imported context' }).click();

  await expect(
    page.getByRole('button', { name: 'Imported context' }),
  ).toHaveAttribute('aria-current', 'page');
  await expect(
    page.getByRole('heading', { name: 'Imported Context Library' }),
  ).toBeVisible();
  await expect(page.getByText('Page 1 of 2')).toBeVisible();
  await expect(page.getByText('Snapshot: #1')).toBeVisible();

  // Page 2 passes exact snapshot #1 returned from page 1
  await page.getByRole('button', { name: 'Next page' }).click();
  await expect(page.getByText('Page 2 of 2')).toBeVisible();
  const callsAfterPage2 = await page.evaluate(() =>
    window.firefliesHostTest!.calls(),
  );
  expect(
    callsAfterPage2.some(
      (c) =>
        c.cmd === 'fireflies_catalog_list' &&
        c.args.offset === 25 &&
        c.args.snapshot === 1,
    ),
  ).toBe(true);

  // Metadata-only entries show honest metadata-only summary notice and keep edit, delete, and Prior context selection disabled
  await expect(
    page.getByText(
      /summary text is not loaded in the metadata-only host slice/i,
    ),
  ).toBeVisible();
  await expect(
    page.getByText('No summary stored for this meeting yet.'),
  ).toHaveCount(0);
  await expect(
    page.getByRole('button', { name: 'Edit local summary (not wired yet)' }),
  ).toBeDisabled();
  await expect(
    page.getByRole('button', { name: 'Delete local copy (not wired yet)' }),
  ).toBeDisabled();
  await expect(
    page.getByRole('button', { name: 'Add to session Prior context' }),
  ).toBeDisabled();

  // Simulated archive mutation invalidates snapshot #1 -> Previous page triggers stale notice & recovery
  await page.evaluate(() => window.firefliesHostTest!.bumpSnapshot());
  await expect(page.getByText('Archive snapshot updated')).toBeVisible();
  await page.getByRole('button', { name: 'Reload from page 1' }).click();
  await expect(page.getByText('Page 1 of 2')).toBeVisible();
  await expect(page.getByText('Snapshot: #2')).toBeVisible();
});

test('mounted Settings -> Integrations and Meetings -> Imported context pass axe-core and have zero overflow at 1280px and 390px', async ({
  page,
}) => {
  await openMountedApp(page, 'ffMode=restartSaved&ffTotal=4');

  for (const width of [1280, 390]) {
    await page.setViewportSize({ width, height: 880 });

    await page.getByRole('button', { name: 'Settings', exact: true }).click();
    await page.getByRole('link', { name: 'Integrations', exact: true }).click();
    await expect(
      page.getByRole('heading', {
        name: 'Granola & Fireflies Context Integrations',
      }),
    ).toBeVisible();
    expect(
      await page.evaluate(
        () =>
          document.documentElement.scrollWidth -
          document.documentElement.clientWidth,
      ),
    ).toBe(0);
    expect(await axeViolations(page)).toEqual([]);

    await page.getByRole('button', { name: 'Meetings', exact: true }).click();
    await page
      .getByRole('button', { name: 'Imported context', exact: true })
      .click();
    await expect(
      page.getByRole('heading', { name: 'Imported Context Library' }),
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

test('imported search is explicitly page-local and a title on the next page remains discoverable', async ({
  page,
}) => {
  await openMountedApp(page, 'ffMode=restartSaved&ffTotal=30');
  await page.getByText('Prior context', { exact: true }).click();
  await page.getByRole('button', { name: 'Browse imported context' }).click();
  const search = page.getByRole('searchbox', {
    name: 'Search titles on this page',
  });
  await expect(search).toBeVisible();
  await expect(search).toHaveAccessibleDescription(
    /Search and filters apply to this page only/,
  );
  await search.fill('Fictional Fireflies meeting 30');
  await expect(
    page.getByText('No meetings on this page match', { exact: true }),
  ).toBeVisible();
  await expect(page.getByText('Page 1 of 2')).toBeVisible();
  await page.getByRole('button', { name: 'Next page' }).click();
  await expect(page.getByText('Page 2 of 2')).toBeVisible();
  await expect(
    page.getByText('Showing 1 of 5 canonical meetings on this page.'),
  ).toBeVisible();
  await expect(
    page.getByRole('list', { name: 'Canonical imported meetings' }),
  ).toContainText('Fictional Fireflies meeting 30');
  const commands = await page.evaluate(() =>
    window.firefliesHostTest!.calls().map((c) => c.cmd),
  );
  expect(
    commands.every(
      (c) => c === 'fireflies_status' || c === 'fireflies_catalog_list',
    ),
  ).toBe(true);
});

for (const transition of ['scope', 'clear', 'catalog'] as const) {
  test(`held imported listing cannot undo a ${transition} change`, async ({
    page,
  }) => {
    await openMountedApp(page);
    await page.getByText('Prior context', { exact: true }).click();
    await page.getByRole('button', { name: 'Browse imported context' }).click();
    await expect(page.getByText('Page 1 of 2')).toBeVisible();
    await page.evaluate(() =>
      window.firefliesHostTest!.holdNext('fireflies_catalog_list'),
    );
    await page.getByRole('button', { name: 'Next page' }).click();
    await page.waitForFunction(
      () => window.firefliesHostTest!.heldCount() === 1,
    );
    await page.evaluate(async (kind) => {
      const host = window.firefliesHostTest!;
      if (kind === 'catalog') return host.bumpSnapshot();
      const status = host.status();
      status.scope =
        kind === 'clear'
          ? null
          : {
              ...status.scope!,
              accountId: 'fictional_new_account',
              workspaceId: 'fictional_new_workspace',
            };
      await host.setStatus(status);
    }, transition);
    await page.evaluate(() => window.firefliesHostTest!.releaseHeld());
    // Follow with a renderer round trip after delivery, without advancing the archive.
    await page
      .getByRole('heading', { name: 'Imported context', exact: true })
      .click();
    await expect(page.getByText('Page 2 of 2')).toHaveCount(0);
    if (transition === 'clear') {
      await expect(
        page.getByText(/No imported Fireflies or Granola archive is retained/),
      ).toBeVisible();
      await expect(
        page.getByRole('navigation', { name: 'Imported context pagination' }),
      ).toHaveCount(0);
    } else {
      if (transition === 'scope') {
        await expect(
          page.getByText('Total retained in scope:', { exact: false }),
        ).toHaveCount(0);
      }
      await expect(page.getByText('Archive snapshot updated')).toBeVisible();
      await expect(
        page.getByRole('button', { name: 'Reload from page 1' }),
      ).toBeEnabled();
      await page.getByRole('button', { name: 'Reload from page 1' }).click();
      await expect(page.getByText('Page 1 of 2')).toBeVisible();
      await expect(page.getByText('Archive snapshot updated')).toHaveCount(0);
    }
    expect(
      await page.evaluate(() =>
        window
          .firefliesHostTest!.calls()
          .every(
            ({ cmd }) =>
              cmd === 'fireflies_status' || cmd === 'fireflies_catalog_list',
          ),
      ),
    ).toBe(true);
  });
}

test('held status cannot reopen the retired scope after a scope event', async ({
  page,
}) => {
  await openMountedApp(page);
  await page.getByText('Prior context', { exact: true }).click();
  await page.getByRole('button', { name: 'Browse imported context' }).click();
  await expect(page.getByText('Page 1 of 2')).toBeVisible();
  await page.evaluate(() =>
    window.firefliesHostTest!.holdNext('fireflies_status'),
  );
  await page.getByRole('button', { name: 'Refresh list' }).click();
  await page.waitForFunction(() => window.firefliesHostTest!.heldCount() === 1);
  await page.evaluate(async () => {
    const host = window.firefliesHostTest!;
    await host.setStatus({ ...host.status(), scope: null });
    host.releaseHeld();
  });
  await expect(
    page.getByText(/No imported Fireflies or Granola archive is retained/),
  ).toBeVisible();
  await expect(page.getByRole('alert')).toHaveCount(0);
  await expect(
    page.getByRole('navigation', { name: 'Imported context pagination' }),
  ).toHaveCount(0);
});

test('retired listing errors cannot unlock or replace a newer reload', async ({
  page,
}) => {
  await openMountedApp(page);
  await page.getByText('Prior context', { exact: true }).click();
  await page.getByRole('button', { name: 'Browse imported context' }).click();
  await expect(page.getByText('Page 1 of 2')).toBeVisible();
  await page.evaluate(() =>
    window.firefliesHostTest!.holdNext('fireflies_catalog_list'),
  );
  await page.getByRole('button', { name: 'Next page' }).click();
  await page.waitForFunction(() => window.firefliesHostTest!.heldCount() === 1);
  await page.evaluate(async () => {
    const host = window.firefliesHostTest!;
    await host.bumpSnapshot();
    host.holdNext('fireflies_catalog_list');
  });
  await page.getByRole('button', { name: 'Reload from page 1' }).click();
  await page.waitForFunction(() => window.firefliesHostTest!.heldCount() === 2);
  await page.evaluate(() =>
    window.firefliesHostTest!.releaseHeld('Fictional retired read failure'),
  );
  await page
    .getByRole('heading', { name: 'Imported context', exact: true })
    .click();
  await expect(page.getByRole('alert')).toHaveCount(0);
  await expect(
    page.getByRole('button', { name: 'Refresh list' }),
  ).toBeDisabled();
  await page.evaluate(() => window.firefliesHostTest!.releaseHeld());
  await expect(page.getByText('Snapshot: #2')).toBeVisible();
  await expect(
    page.getByRole('button', { name: 'Refresh list' }),
  ).toBeEnabled();
});

test('leaving Imported context retires a held status before another listing can start', async ({
  page,
}) => {
  await openMountedApp(page);
  await page.getByText('Prior context', { exact: true }).click();
  await page.getByRole('button', { name: 'Browse imported context' }).click();
  await expect(page.getByText('Page 1 of 2')).toBeVisible();
  await page.evaluate(() =>
    window.firefliesHostTest!.holdNext('fireflies_status'),
  );
  await page.getByRole('button', { name: 'Refresh list' }).click();
  await page.waitForFunction(() => window.firefliesHostTest!.heldCount() === 1);
  await page.getByRole('button', { name: 'Notebook', exact: true }).click();
  const listingCalls = await page.evaluate(
    () =>
      window
        .firefliesHostTest!.calls()
        .filter((c) => c.cmd === 'fireflies_catalog_list').length,
  );
  await page.evaluate(() => window.firefliesHostTest!.releaseHeld());
  await page.getByText('Prior context', { exact: true }).click();
  await page.getByRole('button', { name: 'Browse imported context' }).click();
  await expect(page.getByText('Page 1 of 2')).toBeVisible();
  expect(
    await page.evaluate(
      () =>
        window
          .firefliesHostTest!.calls()
          .filter((c) => c.cmd === 'fireflies_catalog_list').length,
    ),
  ).toBe(listingCalls + 1);
});
