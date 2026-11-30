import AxeBuilder from '@axe-core/playwright';
import { expect, test, type Page } from '@playwright/test';

// Fictional fake host only (tests/fixtures/native-fireflies-host.ts): no real
// Fireflies account, Keychain, network request or cue provider is involved.
async function openImportedContext(page: Page) {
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
  await page.getByText('Prior context', { exact: true }).click();
  await page.getByRole('button', { name: 'Browse imported context' }).click();
  await expect(page.getByText('Page 1 of 2')).toBeVisible();
}

function region(page: Page, title = 'Fictional Fireflies meeting 1') {
  return page.getByRole('region', { name: `Stored summary for ${title}` });
}

async function bodyReadCalls(page: Page) {
  return page.evaluate(() =>
    window
      .firefliesHostTest!.calls()
      .filter((c) => c.cmd === 'fireflies_body_read'),
  );
}

const SUMMARY_TEXT = /Fictional overview 1: the harbor walkway repaint/;

test('the scope is shown before an explicit read of one selected summary, and nothing else is requested', async ({
  page,
}) => {
  await openImportedContext(page);
  const read = region(page);
  await read.getByRole('button', { name: 'Read stored summary…' }).click();

  const disclosure = read.getByRole('group', { name: 'Before reading' });
  await expect(disclosure).toContainText(
    'Read the stored summary of “Fictional Fireflies meeting 1”?',
  );
  await expect(disclosure).toContainText(
    'Only this meeting, from what sync already saved on this computer',
  );
  await expect(disclosure).toContainText('Fireflies · meetings you own');
  await expect(disclosure).toContainText('Not the transcript.');
  await expect(disclosure).toContainText('At most 20,000 characters');
  await expect(disclosure).toContainText(
    'Nothing is added to Prior context or sent to a cue model.',
  );
  expect(await bodyReadCalls(page)).toHaveLength(0);
  expect(
    await new AxeBuilder({ page }).include('.ci-summary-read').analyze(),
  ).toMatchObject({ violations: [] });

  // Cancel at the disclosure reads nothing.
  await disclosure.getByRole('button', { name: 'Cancel' }).click();
  await expect(
    read.getByRole('button', { name: 'Read stored summary…' }),
  ).toBeVisible();
  expect(await bodyReadCalls(page)).toHaveLength(0);

  await read.getByRole('button', { name: 'Read stored summary…' }).click();
  await read.getByRole('button', { name: 'Read summary' }).click();
  await expect(read.getByText(SUMMARY_TEXT)).toBeVisible();
  await expect(
    read.getByRole('region', { name: 'Your local summary' }),
  ).toContainText('Fictional local edit: repaint the harbor walkway');
  await expect(
    read.getByRole('heading', { name: 'Action items' }),
  ).toBeVisible();
  await expect(read).toContainText('Showing 160 of 160 stored characters');
  await expect(read).not.toContainText('cut at the');

  const calls = await bodyReadCalls(page);
  expect(calls).toHaveLength(1);
  const status = await page.evaluate(() => window.firefliesHostTest!.status());
  expect(calls[0].args).toEqual({
    request: {
      lifetime: status.lifetime,
      afterRevision: status.revision,
      scope: status.scope,
      sourceId: 'ff_rec_001',
      entryRevision: 1,
      part: 'summary',
    },
  });
  const commands = await page.evaluate(() =>
    window.firefliesHostTest!.calls().map((c) => c.cmd),
  );
  expect(
    commands.every((c) =>
      [
        'fireflies_status',
        'fireflies_catalog_list',
        'fireflies_body_read',
      ].includes(c),
    ),
  ).toBe(true);
  // The read never selects the meeting for Prior context or a cue model.
  await expect(
    page.getByRole('button', { name: 'Add to session Prior context' }),
  ).toBeDisabled();

  await read.getByRole('button', { name: 'Hide summary' }).click();
  await expect(read.getByText(SUMMARY_TEXT)).toHaveCount(0);
});

for (const action of ['stop', 'disconnect'] as const) {
  test(`a pending read is retired by ${action} and its late reply is never shown`, async ({
    page,
  }) => {
    await openImportedContext(page);
    const read = region(page);
    await page.evaluate(() =>
      window.firefliesHostTest!.holdNext('fireflies_body_read'),
    );
    await read.getByRole('button', { name: 'Read stored summary…' }).click();
    await read.getByRole('button', { name: 'Read summary' }).click();
    await expect(read).toContainText('Reading the stored summary');
    await page.waitForFunction(
      () => window.firefliesHostTest!.heldCount() === 1,
    );

    await page.evaluate((name) => window.firefliesHostTest![name](), action);
    await expect(read).toContainText('Read stopped · nothing shown');
    await expect(read).toContainText(
      'Fireflies sync was stopped, disconnected or set up again',
    );
    await page.evaluate(() => window.firefliesHostTest!.releaseHeld());
    await page.waitForFunction(
      () => window.firefliesHostTest!.heldCount() === 0,
    );
    await expect(read.getByText(SUMMARY_TEXT)).toHaveCount(0);
    await expect(read).toContainText('Read stopped · nothing shown');

    // Retained copies stay readable: a newer, explicit read succeeds.
    await read.getByRole('button', { name: 'Read again…' }).click();
    await read.getByRole('button', { name: 'Read summary' }).click();
    await expect(read.getByText(SUMMARY_TEXT)).toBeVisible();
  });
}

test('cancel retires a pending read and a host restart drops it', async ({
  page,
}) => {
  await openImportedContext(page);
  const read = region(page);
  await page.evaluate(() =>
    window.firefliesHostTest!.holdNext('fireflies_body_read'),
  );
  await read.getByRole('button', { name: 'Read stored summary…' }).click();
  await read.getByRole('button', { name: 'Read summary' }).click();
  await read.getByRole('button', { name: 'Cancel read' }).click();
  await expect(read).toContainText('You cancelled the read.');
  await page.evaluate(() => window.firefliesHostTest!.releaseHeld());
  await page.waitForFunction(() => window.firefliesHostTest!.heldCount() === 0);
  await expect(read.getByText(SUMMARY_TEXT)).toHaveCount(0);

  await page.evaluate(() =>
    window.firefliesHostTest!.holdNext('fireflies_body_read'),
  );
  await read.getByRole('button', { name: 'Read again…' }).click();
  await read.getByRole('button', { name: 'Read summary' }).click();
  await page.waitForFunction(() => window.firefliesHostTest!.heldCount() === 1);
  await page.evaluate(async () => {
    const host = window.firefliesHostTest!;
    host.rotateLifetime();
    await host.setStatus(host.status());
    host.releaseHeld();
  });
  await expect(
    page.getByText('The Fireflies host restarted or changed.'),
  ).toBeVisible();
  await expect(page.getByText(SUMMARY_TEXT)).toHaveCount(0);
});

test('a failed read offers recovery, and a long summary says where it was cut', async ({
  page,
}) => {
  await openImportedContext(page);
  const read = region(page);
  await page.evaluate(() =>
    window.firefliesHostTest!.failNextBodyRead(
      'The local Fireflies archive is unavailable.',
    ),
  );
  await read.getByRole('button', { name: 'Read stored summary…' }).click();
  await read.getByRole('button', { name: 'Read summary' }).click();
  const alert = read.getByRole('alert');
  await expect(alert).toContainText('The summary was not read');
  await expect(alert).toContainText(
    'The local Fireflies archive is unavailable.',
  );
  await alert.getByRole('button', { name: 'Try again…' }).click();
  await read.getByRole('button', { name: 'Read summary' }).click();
  await expect(read.getByText(SUMMARY_TEXT)).toBeVisible();

  await page.evaluate(() =>
    window.firefliesHostTest!.failNextBodyRead(
      'The archive changed. Restart the listing.',
    ),
  );
  await read.getByRole('button', { name: 'Hide summary' }).click();
  await read.getByRole('button', { name: 'Read stored summary…' }).click();
  await read.getByRole('button', { name: 'Read summary' }).click();
  await read
    .getByRole('alert')
    .getByRole('button', { name: 'Refresh list' })
    .click();
  await expect(page.getByText('Page 1 of 2')).toBeVisible();
  await expect(
    read.getByRole('button', { name: 'Read stored summary…' }),
  ).toBeVisible();

  await page
    .getByRole('button', { name: /Fictional Fireflies meeting 2\b/ })
    .click();
  const second = region(page, 'Fictional Fireflies meeting 2');
  await second.getByRole('button', { name: 'Read stored summary…' }).click();
  await second.getByRole('button', { name: 'Read summary' }).click();
  await expect(second).toContainText(
    'Showing 20,000 of 26,400 stored characters · cut at the 20,000-character limit',
  );
  await expect(
    second.getByRole('region', { name: 'Your local summary' }),
  ).toHaveCount(0);
});
