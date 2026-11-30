// The Fireflies local-archive deletion flow as a person meets it: the safe
// choice takes focus, focus returns where it came from, and every outcome is
// said inside the card. Fictional fake host only: no Fireflies account, file
// system or network request.
import { expect, test, type Page } from '@playwright/test';

async function openCard(page: Page) {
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
  await page.getByRole('button', { name: 'Settings', exact: true }).click();
  await page.getByRole('link', { name: 'Integrations', exact: true }).click();
  const card = page.locator('article[data-provider="fireflies"]');
  await expect(card).toContainText('Stored on this computer: 30 meetings');
  return card;
}

for (const width of [1280, 390]) {
  test(`delete: Keep takes focus, Escape and Keep return it, and the outcome is said in the card at ${width}px`, async ({
    page,
  }) => {
    await page.setViewportSize({ width, height: 900 });
    const card = await openCard(page);
    const trigger = card.getByRole('button', {
      name: 'Delete local Fireflies archive…',
    });
    await expect(trigger).toHaveCSS('color', 'rgb(156, 52, 24)');

    await trigger.focus();
    await page.keyboard.press('Enter');
    const confirm = card.getByRole('group', {
      name: 'Confirm deleting local Fireflies archive',
    });
    const keep = confirm.getByRole('button', { name: 'Keep local meetings' });
    const destroy = confirm.getByRole('button', {
      name: 'Delete 30 local meetings',
    });
    await expect(keep).toBeFocused();
    await expect(destroy).toHaveCSS('color', 'rgb(156, 52, 24)');
    // The promises are read in ink; only the question carries the danger tone.
    await expect(confirm.locator('.ci-list-bullets')).toHaveCSS(
      'color',
      'rgb(17, 21, 27)',
    );

    await page.keyboard.press('Escape');
    await expect(confirm).toHaveCount(0);
    await expect(trigger).toBeFocused();

    await trigger.press('Enter');
    await keep.press('Enter');
    await expect(trigger).toBeFocused();

    await trigger.press('Enter');
    await destroy.click();
    const done = card.getByRole('status').filter({
      hasText: 'Deleted 30 local Fireflies meetings from this computer.',
    });
    await expect(done).toBeFocused();
    await expect(card).toContainText('Stored on this computer: 0 meetings');
    await expect(card).not.toContainText('Below, you can delete');
    expect(
      await page.evaluate(
        () => document.documentElement.scrollWidth > window.innerWidth,
      ),
    ).toBe(false);
  });
}

test('delete: a partial failure and a refusal are each said in the card and take focus', async ({
  page,
}) => {
  const card = await openCard(page);
  await page.evaluate(() =>
    window.firefliesHostTest!.failNextDelete(['meetingContent']),
  );
  await card
    .getByRole('button', { name: 'Delete local Fireflies archive…' })
    .click();
  await card.getByRole('button', { name: 'Delete 30 local meetings' }).click();
  const failure = card.getByRole('alert', {
    name: 'Local Fireflies archive not fully deleted',
  });
  await expect(failure).toBeFocused();

  await page.evaluate(() => window.firefliesHostTest!.busyNextDelete());
  await failure.getByRole('button', { name: 'Try deleting again' }).click();
  const refused = card
    .getByRole('alert')
    .filter({ has: page.getByText('Not deleted', { exact: true }) });
  await expect(refused).toContainText(
    'A Fireflies operation is still finishing.',
  );
  await expect(refused).toBeFocused();
  // Said once, in the card, not also at the top of the page.
  await expect(
    page.getByText('A Fireflies operation is still finishing.'),
  ).toHaveCount(1);
});
