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
  await expect(granolaCard).toContainText('Granola sync is not available yet');
  await expect(granolaCard).not.toContainText(
    'What you can do with imported meetings',
  );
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
    'Paused after restart. Reconnect to resume.',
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

  // Deleting the local archive is offered, separately from Disconnect
  await expect(
    firefliesCard.getByRole('button', {
      name: 'Delete local Fireflies archive…',
    }),
  ).toBeEnabled();

  // Disconnect keeps retained metadata count intact
  await firefliesCard.getByRole('button', { name: 'Disconnect…' }).click();
  await firefliesCard
    .getByRole('button', { name: 'Disconnect Fireflies' })
    .click();
  await expect(firefliesCard).toHaveAttribute(
    'data-sync-state',
    'disconnected',
  );
  await expect(firefliesCard).toContainText('30 meetings');
});

test('non-macOS platform shows credential store unavailable before network without connect form', async ({
  page,
}) => {
  await openMountedApp(page, 'ffMode=unsupportedPlatform');

  await page.getByRole('button', { name: 'Settings', exact: true }).click();
  await page.getByRole('link', { name: 'Integrations', exact: true }).click();

  const firefliesCard = page.locator('article[data-provider="fireflies"]');
  await expect(firefliesCard).toContainText(
    'Key storage is not available on this platform yet',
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
  await expect(
    page.getByText('Page 1 of 2 · 30 meetings stored'),
  ).toBeVisible();
  await expect(page.getByText('Snapshot #1')).toBeVisible();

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
    page.getByText(/Its text is loaded only when you read it/i),
  ).toBeVisible();
  await expect(
    page.getByText('No summary stored for this meeting yet.'),
  ).toHaveCount(0);
  await expect(
    page.getByRole('button', {
      name: 'Edit local summary (not available yet)',
    }),
  ).toBeDisabled();
  await expect(
    page.getByRole('button', { name: 'Delete local copy (not available yet)' }),
  ).toBeDisabled();
  await expect(
    page.getByRole('button', { name: 'Add to session Prior context' }),
  ).toBeDisabled();

  // Simulated archive mutation invalidates snapshot #1 -> Previous page triggers stale notice & recovery
  await page.evaluate(() => window.firefliesHostTest!.bumpSnapshot());
  await expect(page.getByText('Archive snapshot updated')).toBeVisible();
  await page.getByRole('button', { name: 'Reload from page 1' }).click();
  await expect(
    page.getByText('Page 1 of 2 · 30 meetings stored'),
  ).toBeVisible();
  await expect(page.getByText('Snapshot #2')).toBeVisible();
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
    page.getByText('Showing 1 of 5 meetings on this page.'),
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
        page.getByText('No meetings have been imported from Fireflies yet.'),
      ).toBeVisible();
      await expect(
        page.getByRole('navigation', { name: 'Imported context pagination' }),
      ).toHaveCount(0);
    } else {
      if (transition === 'scope') {
        await expect(
          page.getByText('meetings stored', { exact: false }),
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

test.describe('Imported context with nothing to list', () => {
  const view = (page: Page) =>
    page.getByRole('region', { name: 'Imported context archive' });
  const open = async (page: Page) => {
    await page.getByRole('button', { name: 'Meetings', exact: true }).click();
    await page
      .getByRole('button', { name: 'Imported context', exact: true })
      .click();
  };
  /** Refuses one native command, or one event subscription. */
  const refuse = (page: Page, command: string, event = '') =>
    page.evaluate(
      ([command, event]) => {
        const internals = (
          window as unknown as {
            __TAURI_INTERNALS__: {
              invoke: (
                name: string,
                args?: { event?: string },
              ) => Promise<unknown>;
            };
          }
        ).__TAURI_INTERNALS__;
        const before = internals.invoke;
        internals.invoke = async (name, args, ...rest) => {
          if (name === command && (!event || args?.event === event))
            throw 'Fictional refusal.';
          return (before as (...all: unknown[]) => Promise<unknown>)(
            name,
            args,
            ...rest,
          );
        };
      },
      [command, event] as const,
    );
  const plain = async (page: Page) => {
    // The page title is said once, and no sentence is about the app's insides.
    await expect(
      page.getByRole('heading', { name: /imported context/i }),
    ).toHaveCount(1);
    await expect(page.getByRole('main')).not.toContainText(
      /\b(host|archive|binding|unactivated|retained)\b/i,
    );
    await expect(
      view(page).getByRole('button', { name: 'Open Settings → Integrations' }),
    ).toBeVisible();
  };

  test('says it is checking, then that nothing was imported yet', async ({
    page,
  }) => {
    await openMountedApp(page, 'ffMode=fresh');
    await page.evaluate(() =>
      window.firefliesHostTest!.holdNext('fireflies_status'),
    );
    await open(page);
    const said = view(page).getByRole('status');
    await expect(said).toHaveText('Checking for imported meetings…');
    await page.waitForFunction(
      () => window.firefliesHostTest!.heldCount() === 1,
    );
    await page.evaluate(() => window.firefliesHostTest!.releaseHeld());
    await expect(said).toHaveText(
      'No meetings have been imported from Fireflies yet.',
    );
    await plain(page);
  });

  test('does not call it empty when imported meetings cannot be read', async ({
    page,
  }) => {
    await openMountedApp(page, 'ffMode=restartSaved');
    await refuse(page, 'fireflies_status');
    await open(page);
    await expect(view(page).getByRole('status')).toHaveText(
      'Imported meetings are unavailable right now.',
    );
    await plain(page);
  });

  test('a failed check is said once', async ({ page }) => {
    await openMountedApp(page, 'ffMode=restartSaved');
    await refuse(page, 'plugin:event|listen', 'fireflies:status_changed');
    await open(page);
    await expect(page.getByRole('alert')).toHaveText(
      'Imported context updates are unavailable. Reopen this view to try again.',
    );
    await expect(view(page).getByRole('status')).toHaveCount(0);
    await plain(page);
  });

  test('a connected account with no stored meetings is not blamed on a search', async ({
    page,
  }) => {
    await openMountedApp(page, 'ffMode=restartSaved&ffTotal=0');
    await open(page);
    await expect(
      page.getByText(
        'No meetings are stored for this Fireflies account and date range.',
      ),
    ).toBeVisible();
    await expect(page.getByText('No meetings on this page match')).toHaveCount(
      0,
    );
  });
});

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
    page.getByText('No meetings have been imported from Fireflies yet.'),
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
  await expect(page.getByText('Snapshot #2')).toBeVisible();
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

test('Settings -> Integrations ignores out-of-order older status events and held startup/command replies', async ({
  page,
}) => {
  await openMountedApp(page, 'ffMode=restartSaved');

  // Hold initial fireflies_status when entering Settings -> Integrations.
  await page.evaluate(() =>
    window.firefliesHostTest!.holdNext('fireflies_status'),
  );
  await page.getByRole('button', { name: 'Settings', exact: true }).click();
  await page.getByRole('link', { name: 'Integrations', exact: true }).click();
  await page.waitForFunction(() => window.firefliesHostTest!.heldCount() === 1);

  // Capture old startup revision (1) and publish a newer disconnected status (revision 2).
  await page.evaluate(async () => {
    const host = window.firefliesHostTest!;
    const current = host.status();
    await host.setStatus({
      ...current,
      keyState: 'notSet',
      credentialVerified: false,
      autoSyncOptIn: false,
      status: current.status
        ? { ...current.status, state: 'disconnected' }
        : null,
    });
  });

  const firefliesCard = page.locator('article[data-provider="fireflies"]');
  await expect(firefliesCard).toHaveAttribute(
    'data-sync-state',
    'disconnected',
  );

  // Release the held older startup status reply (revision 1, paused): must not regress disconnected state!
  await page.evaluate(() => window.firefliesHostTest!.releaseHeld());
  await expect(firefliesCard).toHaveAttribute(
    'data-sync-state',
    'disconnected',
  );

  // Deliver an explicit out-of-order older status_changed event (revision 1, fetching): must be ignored!
  await page.evaluate(async () => {
    const host = window.firefliesHostTest!;
    const current = host.status();
    await host.emitRawStatus({
      ...current,
      revision: 1,
      credentialVerified: true,
      status: current.status ? { ...current.status, state: 'fetching' } : null,
    });
  });
  await expect(firefliesCard).toHaveAttribute(
    'data-sync-state',
    'disconnected',
  );

  // Reconnect (revision 3), hold a sync_now reply (revision 4), deliver newer pause (revision 5),
  // then release the held older sync_now reply: paused must remain visible!
  await firefliesCard
    .getByLabel('Fireflies API key')
    .fill('ff_fictional_key_ordering');
  await firefliesCard
    .getByRole('button', { name: 'Connect Fireflies' })
    .click();
  await expect(firefliesCard).toHaveAttribute('data-sync-state', 'paused');

  await page.evaluate(() =>
    window.firefliesHostTest!.holdNext('fireflies_sync_now'),
  );
  await firefliesCard.getByRole('button', { name: 'Check now' }).click();
  await page.waitForFunction(() => window.firefliesHostTest!.heldCount() === 1);

  await page.evaluate(async () => {
    const host = window.firefliesHostTest!;
    const current = host.status();
    await host.setStatus({
      ...current,
      keyState: 'notSet',
      credentialVerified: false,
      autoSyncOptIn: false,
      status: current.status
        ? { ...current.status, state: 'disconnected' }
        : null,
    });
    host.releaseHeld();
  });

  await expect(firefliesCard).toHaveAttribute(
    'data-sync-state',
    'disconnected',
  );
});

test('Settings -> Integrations reloads authoritative baseline on unexpected host lifetime', async ({
  page,
}) => {
  await openMountedApp(page, 'ffMode=restartSaved');
  await page.getByRole('button', { name: 'Settings', exact: true }).click();
  await page.getByRole('link', { name: 'Integrations', exact: true }).click();

  const firefliesCard = page.locator('article[data-provider="fireflies"]');
  await expect(firefliesCard).toHaveAttribute('data-sync-state', 'paused');

  // Rotate the authoritative host lifetime to disconnected, then emit a foreign-lifetime
  // event claiming fetching: the view must NOT adopt the foreign event and must reload baseline.
  await page.evaluate(async () => {
    const host = window.firefliesHostTest!;
    const newLifetime = host.rotateLifetime();
    const authoritative = {
      ...host.status(),
      lifetime: newLifetime,
      revision: 2,
      keyState: 'notSet' as const,
      credentialVerified: false,
      status: host.status().status
        ? { ...host.status().status!, state: 'disconnected' as const }
        : null,
    };
    await host.setStatus(authoritative);
    // Emit a third, unrecognized lifetime event claiming fetching; reloadBaseline reads authoritative disconnected.
    await host.emitRawStatus({
      ...authoritative,
      lifetime: '9'.repeat(64),
      revision: 99,
      credentialVerified: true,
      status: { ...authoritative.status!, state: 'fetching' },
    });
  });

  await expect(firefliesCard).toHaveAttribute(
    'data-sync-state',
    'disconnected',
  );
});

test('Imported context ignores stale out-of-order status and catalog events', async ({
  page,
}) => {
  await openMountedApp(page);
  await page.getByText('Prior context', { exact: true }).click();
  await page.getByRole('button', { name: 'Browse imported context' }).click();
  await expect(page.getByText('Page 1 of 2')).toBeVisible();

  // Advance host to revision 3 via setStatus (same scope), then hold page 2 listing.
  await page.evaluate(async () => {
    const host = window.firefliesHostTest!;
    await host.setStatus(host.status());
    await host.setStatus(host.status());
  });
  await expect(page.getByText('Page 1 of 2')).toBeVisible();

  await page.evaluate(() =>
    window.firefliesHostTest!.holdNext('fireflies_catalog_list'),
  );
  await page.getByRole('button', { name: 'Next page' }).click();
  await page.waitForFunction(() => window.firefliesHostTest!.heldCount() === 1);

  // Deliver stale out-of-order status (revision 1, scope: null) and stale catalog_changed (revision 1):
  // neither may clear the listing, show a stale banner, or retire the active page 2 read!
  await page.evaluate(async () => {
    const host = window.firefliesHostTest!;
    const current = host.status();
    await host.emitRawStatus({ ...current, revision: 1, scope: null });
    await host.emitRawCatalogChanged({
      lifetime: current.lifetime!,
      revision: 1,
    });
    host.releaseHeld();
  });

  await expect(page.getByText('Page 2 of 2')).toBeVisible();
  await expect(page.getByText('Archive snapshot updated')).toHaveCount(0);
});

test('Imported context treats an unexpected host lifetime as a reload boundary', async ({
  page,
}) => {
  await openMountedApp(page);
  await page.getByText('Prior context', { exact: true }).click();
  await page.getByRole('button', { name: 'Browse imported context' }).click();
  await expect(page.getByText('Page 1 of 2')).toBeVisible();

  // Rotate controller lifetime and emit a status event carrying the new lifetime:
  // view must clear the stale listing and require explicit Reload from page 1.
  await page.evaluate(async () => {
    const host = window.firefliesHostTest!;
    const newLifetime = host.rotateLifetime();
    await host.emitRawStatus({
      ...host.status(),
      lifetime: newLifetime,
      revision: 1,
    });
  });

  await expect(
    page.getByText(/host restarted or changed\. Reload from page 1/i),
  ).toBeVisible();
  await expect(page.getByText('Page 1 of 2')).toHaveCount(0);

  await page.getByRole('button', { name: 'Reload from page 1' }).click();
  await expect(page.getByText('Page 1 of 2')).toBeVisible();
  await expect(page.getByText('Archive snapshot updated')).toHaveCount(0);
});

test('leaving and returning to Settings -> Integrations isolates held older command failure from newer state', async ({
  page,
}) => {
  await openMountedApp(page, 'ffMode=restartSaved');
  await page.getByRole('button', { name: 'Settings', exact: true }).click();
  await page.getByRole('link', { name: 'Integrations', exact: true }).click();

  const firefliesCard = page.locator('article[data-provider="fireflies"]');
  await firefliesCard
    .getByRole('button', { name: 'Reconnect using saved Keychain key' })
    .click();
  await expect(firefliesCard).toHaveAttribute('data-sync-state', 'paused');

  // Hold a Check now command, navigate away to Notebook, then return to Settings -> Integrations.
  await page.evaluate(() =>
    window.firefliesHostTest!.holdNext('fireflies_sync_now'),
  );
  await firefliesCard.getByRole('button', { name: 'Check now' }).click();
  await page.waitForFunction(() => window.firefliesHostTest!.heldCount() === 1);

  await page.getByRole('button', { name: 'Notebook', exact: true }).click();
  await page.getByRole('button', { name: 'Settings', exact: true }).click();
  await page.getByRole('link', { name: 'Integrations', exact: true }).click();

  // Fail the retired older command from the previous mount: must not show an alert or regress state.
  await page.evaluate(() =>
    window.firefliesHostTest!.releaseHeld('Fictional retired sync error'),
  );
  await expect(page.getByText('Fictional retired sync error')).toHaveCount(0);
  await expect(firefliesCard).toHaveAttribute('data-sync-state', 'fetching');
});

for (const width of [390, 1320])
  test(`Disconnect… asks right under its button at ${width}px and the focus follows the question`, async ({
    page,
  }) => {
    await page.setViewportSize({ width, height: 844 });
    await openMountedApp(page, 'ffMode=restartSaved');
    await page.getByRole('button', { name: 'Settings', exact: true }).click();
    await page.getByRole('link', { name: 'Integrations', exact: true }).click();
    const card = page.locator('article[data-provider="fireflies"]');
    const ask = card.getByRole('button', { name: 'Disconnect…' });
    const question = card.getByRole('group', {
      name: 'Confirm disconnecting Fireflies',
    });
    /** Within the card, so that scrolling does not count. */
    const place = (selector: string) =>
      card.evaluate((node, selector) => {
        const box = node.querySelector(selector)!.getBoundingClientRect();
        const top = node.getBoundingClientRect().top;
        return { top: box.top - top, bottom: box.bottom - top };
      }, selector);

    const button = await place('[data-disconnect]');
    await ask.focus();
    await page.keyboard.press('Enter');
    const cancel = question.getByRole('button', { name: 'Cancel' });
    await expect(cancel).toBeFocused();
    const box = await place('[aria-label="Confirm disconnecting Fireflies"]');
    expect(Math.abs(box.top - button.bottom)).toBeLessThan(80);
    await expect(question).toContainText(
      'Disconnect Fireflies? (Keeps local archive)',
    );
    expect(
      await page.evaluate(
        () => document.documentElement.scrollWidth - innerWidth,
      ),
    ).toBeLessThanOrEqual(0);

    await page.waitForTimeout(650);
    await page.keyboard.press('Enter');
    await expect(question).toHaveCount(0);
    await expect(ask).toBeFocused();
    const disconnects = () =>
      page.evaluate(
        () =>
          window
            .firefliesHostTest!.calls()
            .filter(({ cmd }) => cmd === 'fireflies_disconnect').length,
      );
    expect(await disconnects()).toBe(0);

    await page.waitForTimeout(650);
    await page.keyboard.press('Enter');
    await question
      .getByRole('button', { name: 'Disconnect Fireflies' })
      .focus();
    await page.keyboard.press('Enter');
    await expect(card).toHaveAttribute('data-sync-state', 'disconnected');
    await expect(
      card.getByRole('heading', { name: 'Fireflies', exact: true }),
    ).toBeFocused();
    expect(await disconnects()).toBe(1);
  });

test('Integrations says every limit in words and shows no internal identifier but the account ID', async ({
  page,
}) => {
  await openMountedApp(page, 'ffMode=restartSaved');
  await page.getByRole('button', { name: 'Settings', exact: true }).click();
  await page.getByRole('link', { name: 'Integrations', exact: true }).click();
  const granola = page.locator('article[data-provider="granola"]');
  const fireflies = page.locator('article[data-provider="fireflies"]');
  await expect(fireflies).toContainText('Account: Key saved, not checked');

  // Every code the native side can report for the whole archive, and one that
  // only a newer one would.
  const codes = [
    'accountScoped',
    'noWorkspaceBinding',
    'offsetScanNotSnapshot',
    'accessibleHistoryOnly',
    'providerCreationDateNotMeetingDate',
    'noDeletionFeed',
    'appOutputsAndCustomSummarySectionsNotImported',
    'mediaNotImported',
    'liveRecordsDeferred',
    'last30TranscriptCreationDaysNotMeetingDays',
    'allAvailableCreationDatesRequested',
    'olderOrUnknownRevision',
    'scanIncomplete',
    'aLimitFromALaterVersion',
  ];
  await page.evaluate(async (coverage) => {
    const host = window.firefliesHostTest!;
    const now = host.status();
    await host.setStatus({
      ...now,
      revision: (now.revision ?? 0) + 1,
      credentialVerified: true,
      status: { ...now.status!, coverage },
    });
  }, codes);
  await expect(fireflies).toContainText('Account: Connected');

  for (const card of [granola, fireflies])
    await card.locator('summary', { hasText: 'Technical details' }).click();
  await expect(granola).toContainText(
    'TalkQTE cannot yet confirm which Granola workspace it would read from.',
  );
  // One sentence each, all different, and only the unknown one says so.
  const limits = await fireflies
    .locator('details', { hasText: 'Technical details' })
    .getByRole('listitem')
    .allInnerTexts();
  const sentences = limits.filter(
    (text) => !/^(Connection|Fireflies account)/.test(text),
  );
  expect(sentences).toHaveLength(codes.length);
  expect(new Set(sentences).size).toBe(codes.length);
  expect(
    sentences.filter((text) => text.startsWith('Another limit applies')),
  ).toHaveLength(1);

  await expect(
    fireflies.getByText('Fireflies account ID: user_harbor_04'),
  ).toBeVisible();
  const words = (
    await page.getByRole('region', { name: /Context Integrations/ }).innerText()
  ).replace('user_harbor_04', '');
  // A joined-up name such as workspaceBindingUnverified or user_id.
  expect(
    words.match(
      /\b[a-z]+(?:[A-Z][a-z]+|\d+[A-Z][a-z]+)+\w*|\b[a-z]+_[a-z_]+\b/g,
    ),
  ).toBeNull();
});

test('Imported context says a meeting’s limits in the words Integrations uses, with no code', async ({
  page,
}) => {
  await openMountedApp(page, 'ffMode=restartSaved&ffTotal=3');
  await page.getByText('Prior context', { exact: true }).click();
  await page.getByRole('button', { name: 'Browse imported context' }).click();
  const detail = page.getByRole('article', {
    name: 'Details for Fictional Fireflies meeting 1',
  });
  await detail.getByText('Record details', { exact: true }).click();
  const notes = detail
    .getByText('Coverage notes', { exact: true })
    .locator('xpath=following-sibling::ul[1]');
  const sentences = await notes.getByRole('listitem').allInnerTexts();
  expect(sentences.length).toBeGreaterThan(0);
  for (const sentence of sentences)
    expect(sentence).toMatch(/^[A-Z][^]*\s[^]*\.$/);
  await expect(notes).toContainText(
    'Only what your own Fireflies account can see is read.',
  );
  // A joined-up name such as accountScoped.
  expect((await notes.innerText()).match(/\b[a-z]+[A-Z]\w*/g)).toBeNull();
  await expect(notes.locator('code')).toHaveCount(0);
});
