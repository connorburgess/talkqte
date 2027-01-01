// Rolling UI/UX pass 1: Integrations settings, the Imported Context Library
// and the Fireflies summary read keep scope, privacy and consent statements
// visible while engineering detail folds into closed disclosures. Fictional
// fixtures only: no Fireflies or Granola account, key or network request.
import { expect, test, type Page } from '@playwright/test';
import { standIn } from './fixtures/stand-in';

async function openFireflies(page: Page, query = '') {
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
  await page.goto(`/?ffMode=restartSaved&ffTotal=30&keys=set${query}`);
  await page.waitForFunction(() => !!window.firefliesHostTest);
}

async function openLibrary(page: Page) {
  await openFireflies(page);
  await page.getByText('Prior context', { exact: true }).click();
  await page.getByRole('button', { name: 'Browse imported context' }).click();
  await expect(
    page.getByText('Page 1 of 2 · 30 meetings stored'),
  ).toBeVisible();
  await expect(page.getByText('Snapshot #1')).toBeVisible();
  await expect(page.locator('.ci-root').first()).not.toContainText(
    'Total retained in scope',
  );
}

async function openIntegrations(page: Page) {
  await page.getByRole('button', { name: 'Settings', exact: true }).click();
  await page
    .getByRole('navigation', { name: 'Settings sections' })
    .getByRole('link', { name: 'Integrations', exact: true })
    .click();
}

test('a build without the Fireflies connector never tells a Mac user that Windows key storage is missing', async ({
  page,
}) => {
  await standIn(page, '/?live');
  await openIntegrations(page);
  const fireflies = page.locator('article[data-provider="fireflies"]');
  await expect(fireflies).toBeVisible();
  await expect(fireflies).not.toContainText('Key storage is not available');
  await expect(fireflies).not.toContainText('Windows and Linux');
  await expect(
    page.getByText('Automatic sync is not available yet'),
  ).toBeVisible();
});

test('Integrations keep plain limits visible and fold the finer limits and planned work', async ({
  page,
}) => {
  await openFireflies(page);
  await openIntegrations(page);
  const fireflies = page.locator('article[data-provider="fireflies"]');

  // The restart explanation leads the card, before the reconnect form.
  const callout = fireflies.getByText(
    'Paused after restart. Reconnect to resume.',
  );
  const form = fireflies.getByRole('form', {
    name: 'Connect Fireflies account',
  });
  await expect(callout).toBeVisible();
  expect((await callout.boundingBox())!.y).toBeLessThan(
    (await form.boundingBox())!.y,
  );

  await expect(fireflies).toContainText('Stored on this computer: 30 meetings');
  await expect(fireflies.getByText('What sync covers')).toBeVisible();
  await expect(fireflies).not.toContainText('listing IPC');
  const limit = fireflies.getByText(
    'Only what your own Fireflies account can see is read. With “All you can access”, that can include meetings other people own.',
  );
  await expect(limit).toBeHidden();
  const technical = fireflies.locator('summary', {
    hasText: 'Technical details',
  });
  await technical.focus();
  await page.keyboard.press('Enter');
  await expect(limit).toBeVisible();

  // Planned, not built work is one closed disclosure at the end.
  await expect(page.getByText(/AskFred Custom MCP Connector/)).toBeHidden();
  await expect(
    page.getByText('TalkQTE never writes back to Granola or Fireflies', {
      exact: false,
    }),
  ).toBeVisible();
});

test('the library explains a disabled Add and keeps record internals in Record details', async ({
  page,
}) => {
  await openLibrary(page);
  const detail = page.getByRole('article', {
    name: 'Details for Fictional Fireflies meeting 1',
  });
  const add = detail.getByRole('button', {
    name: 'Add to session Prior context',
  });
  await expect(add).toBeDisabled();
  await expect(add).toHaveAccessibleDescription(
    /cannot be added to a session yet/,
  );
  await expect(detail).toContainText('Not approved for cloud cue models.');
  await expect(detail.getByText(/summaryJson/)).toBeHidden();
  await detail.getByText('Record details', { exact: true }).click();
  await expect(detail.getByText(/summaryJson/)).toBeVisible();
  await expect(page.locator('.ci-root').first()).not.toContainText('canonical');
});

test('on a narrow window, choosing a meeting brings its detail into view and focus', async ({
  page,
}) => {
  await page.setViewportSize({ width: 390, height: 844 });
  await openLibrary(page);
  const list = page.getByRole('list', { name: 'Canonical imported meetings' });
  await list
    .getByRole('button', { name: /Fictional Fireflies meeting 7/ })
    .click();
  const heading = page.getByRole('heading', {
    name: 'Fictional Fireflies meeting 7',
    level: 3,
  });
  await expect(heading).toBeFocused();
  await expect(heading).toBeInViewport();
  expect(
    await page.evaluate(
      () => document.documentElement.scrollWidth > window.innerWidth,
    ),
  ).toBe(false);
});

test('Providers active setup uses headings, not eyebrows, and a saved key is not amber', async ({
  page,
}) => {
  await standIn(page, '/?live&keys=set');
  await page.getByRole('button', { name: 'Settings', exact: true }).click();
  const keys = page.getByRole('region', { name: 'Your API keys' });
  await expect(
    keys.getByRole('heading', { name: 'Transcription', level: 4 }),
  ).toBeVisible();
  await expect(
    keys.getByRole('heading', { name: 'Cues & meeting notes', level: 4 }),
  ).toBeVisible();
  const saved = keys.locator('.provider-key-state.is-set').first();
  await expect(saved).toBeVisible();
  await expect(saved).not.toHaveCSS('color', 'rgb(135, 85, 0)');
});
