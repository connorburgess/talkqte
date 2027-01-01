import AxeBuilder from '@axe-core/playwright';
import { expect, test, type Page } from '@playwright/test';

// Fictional fake host only (tests/fixtures/native-fireflies-host.ts): no real
// Fireflies account, Keychain, file system or network request is involved.
async function openApp(page: Page) {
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
  await page.goto('/?ffMode=restartSaved&ffTotal=30&keys=set');
  await page.waitForFunction(() => !!window.firefliesHostTest);
}

async function openIntegrations(page: Page) {
  await page.getByRole('button', { name: 'Settings', exact: true }).click();
  await page.getByRole('link', { name: 'Integrations', exact: true }).click();
  const card = page.locator('article[data-provider="fireflies"]');
  await expect(card).toContainText('Stored on this computer: 30 meetings');
  return card;
}

async function deleteCalls(page: Page) {
  return page.evaluate(
    () =>
      window
        .firefliesHostTest!.calls()
        .filter((c) => c.cmd === 'fireflies_delete_local_archive').length,
  );
}

test('the confirmation says what goes and what stays, and deleting empties the library', async ({
  page,
}) => {
  await openApp(page);
  const card = await openIntegrations(page);

  await card
    .getByRole('button', { name: 'Delete local Fireflies archive…' })
    .click();
  const confirm = card.getByRole('group', {
    name: 'Confirm deleting local Fireflies archive',
  });
  await expect(confirm).toContainText(
    'Delete all 30 local Fireflies meetings from this computer?',
  );
  await expect(confirm).toContainText(
    'Removes their transcripts, summaries, speakers and meeting details, and your local summary edits, from this computer',
  );
  await expect(confirm).toContainText('Nothing is deleted at Fireflies.');
  await expect(confirm).toContainText('A running scan is stopped first.');
  await expect(confirm).toContainText(
    'Your Fireflies connection and saved API key stay',
  );
  await expect(confirm).toContainText(
    'TalkQTE has not copied these meetings into Prior context or saved meetings',
  );
  await expect(confirm).toContainText('Time Machine');
  expect(
    await new AxeBuilder({ page })
      .include('article[data-provider="fireflies"]')
      .disableRules(['color-contrast'])
      .analyze(),
  ).toMatchObject({ violations: [] });

  // Keeping the meetings sends nothing.
  await confirm.getByRole('button', { name: 'Keep local meetings' }).click();
  await expect(confirm).toHaveCount(0);
  expect(await deleteCalls(page)).toBe(0);
  await expect(card).toContainText('Stored on this computer: 30 meetings');

  await card
    .getByRole('button', { name: 'Delete local Fireflies archive…' })
    .click();
  await card.getByRole('button', { name: 'Delete 30 local meetings' }).click();
  await expect(
    page.getByText(
      'Deleted 30 local Fireflies meetings from this computer. Nothing was deleted at Fireflies.',
    ),
  ).toBeVisible();
  expect(await deleteCalls(page)).toBe(1);
  await expect(card).toContainText('Stored on this computer: 0 meetings');
  await expect(
    card.getByRole('button', { name: /Delete local Fireflies archive/ }),
  ).toHaveCount(0);
  // The key and connection are left alone.
  const status = await page.evaluate(() => window.firefliesHostTest!.status());
  expect(status.keyState).toBe('saved');
  expect(status.deleteFailures).toEqual([]);
  expect(
    (await page.evaluate(() => window.firefliesHostTest!.calls())).some(
      (c) => c.cmd === 'fireflies_disconnect',
    ),
  ).toBe(false);

  // Meetings -> Imported context now lists nothing.
  await page.getByRole('button', { name: 'Meetings', exact: true }).click();
  await page.getByRole('button', { name: 'Imported context' }).click();
  await expect(page.getByText('Page 1 of 1 · 0 meetings stored')).toBeVisible();
  await expect(page.getByText('Fictional Fireflies meeting 1')).toHaveCount(0);
});

test('a partial deletion is reported with what remains, and a retry finishes it', async ({
  page,
}) => {
  await openApp(page);
  const card = await openIntegrations(page);
  await page.evaluate(() =>
    window.firefliesHostTest!.failNextDelete([
      'meetingContent',
      'archiveFolder',
    ]),
  );
  await card
    .getByRole('button', { name: 'Delete local Fireflies archive…' })
    .click();
  await card.getByRole('button', { name: 'Delete 30 local meetings' }).click();

  await expect(
    page.getByText(
      'Some local Fireflies files could not be deleted. Try again.',
    ),
  ).toBeVisible();
  const failure = card.getByRole('alert', {
    name: 'Local Fireflies archive not fully deleted',
  });
  await expect(failure).toContainText(
    'Not finished: meeting transcripts and summaries are still on this computer; an archive folder could not be removed. 30 meetings are still listed.',
  );
  await expect(page.getByText(/^Deleted /)).toHaveCount(0);
  await expect(card).toContainText('Stored on this computer: 30 meetings');

  await failure.getByRole('button', { name: 'Try deleting again' }).click();
  await expect(failure).toHaveCount(0);
  await expect(card).toContainText('Stored on this computer: 0 meetings');
  await expect(
    page.getByText('Deleted the local Fireflies archive from this computer.'),
  ).toBeVisible();
  expect(await deleteCalls(page)).toBe(2);
});

test('a refused deletion during a page in flight keeps everything and can be retried', async ({
  page,
}) => {
  await openApp(page);
  const card = await openIntegrations(page);
  await page.evaluate(() => window.firefliesHostTest!.busyNextDelete());
  await card
    .getByRole('button', { name: 'Delete local Fireflies archive…' })
    .click();
  await card.getByRole('button', { name: 'Delete 30 local meetings' }).click();
  await expect(
    page.getByText('A Fireflies operation is still finishing.'),
  ).toBeVisible();
  await expect(card).toContainText('Stored on this computer: 30 meetings');
  expect(
    await page.evaluate(() => window.firefliesHostTest!.retainedCount()),
  ).toBe(30);

  await card
    .getByRole('button', { name: 'Delete local Fireflies archive…' })
    .click();
  await card.getByRole('button', { name: 'Delete 30 local meetings' }).click();
  await expect(card).toContainText('Stored on this computer: 0 meetings');
});

test('Disconnect says it removes the Keychain key, keeps the meetings and revokes nothing', async ({
  page,
}) => {
  await openApp(page);
  const card = await openIntegrations(page);
  await card.getByRole('button', { name: 'Disconnect…' }).click();
  const confirm = card.getByRole('group', {
    name: 'Confirm disconnecting Fireflies',
  });
  await expect(confirm).toContainText(
    'removes the saved API key from this Mac’s Keychain. The key is not revoked at Fireflies',
  );
  await expect(confirm).toContainText(
    'stay on this computer until you delete them with Delete local Fireflies archive.',
  );
});

test('a summary read pending when the archive is deleted is retired', async ({
  page,
}) => {
  await openApp(page);
  await page.getByText('Prior context', { exact: true }).click();
  await page.getByRole('button', { name: 'Browse imported context' }).click();
  await expect(page.getByText('Page 1 of 2')).toBeVisible();
  const read = page.getByRole('region', {
    name: 'Stored summary for Fictional Fireflies meeting 1',
  });
  await page.evaluate(() =>
    window.firefliesHostTest!.holdNext('fireflies_body_read'),
  );
  await read.getByRole('button', { name: 'Read stored summary…' }).click();
  await read.getByRole('button', { name: 'Read summary' }).click();
  await page.waitForFunction(() => window.firefliesHostTest!.heldCount() === 1);

  // Deletion from Settings, delivered here as the host's events.
  await page.evaluate(() =>
    (
      window as unknown as {
        __TAURI_INTERNALS__: { invoke: (cmd: string) => Promise<unknown> };
      }
    ).__TAURI_INTERNALS__.invoke('fireflies_delete_local_archive'),
  );
  await expect(read).toContainText('Read stopped · nothing shown');
  await page.evaluate(() => window.firefliesHostTest!.releaseHeld());
  await expect(page.getByText(/Fictional overview 1/)).toHaveCount(0);

  await page.getByRole('button', { name: 'Reload from page 1' }).click();
  await expect(page.getByText('Page 1 of 1 · 0 meetings stored')).toBeVisible();
});
