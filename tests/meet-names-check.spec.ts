import AxeBuilder from '@axe-core/playwright';
import { expect, test, type Page } from '@playwright/test';
import type { MeetNamesConfig } from './fixtures/native-meet-names';

// Settings → Check what Google Meet shows, against a fictional native
// stand-in (tests/fixtures/native-meet-names.ts). No window is read and
// macOS is asked nothing; the reader, its bounds and the companion's lack
// of access are covered by the `meet_names` Rust tests.

const MARKER = 'Fictional-Marker-Kestrel';

async function open(page: Page, config: MeetNamesConfig = {}, query = '') {
  await page.addInitScript((init) => {
    window.meetNamesConfig = init;
  }, config);
  await page.route(/:\d+\/(\?.*)?$/, async (route) => {
    if (route.request().resourceType() !== 'document') return route.continue();
    const response = await route.fetch();
    await route.fulfill({
      response,
      body: (await response.text()).replace(
        '/src/main.tsx',
        '/tests/fixtures/native-meet-names.ts',
      ),
    });
  });
  await page.goto(`/${query}`);
  await page.waitForFunction(() => !!window.meetNamesTest);
  await page.getByRole('button', { name: 'Settings', exact: true }).click();
  await page
    .getByRole('navigation', { name: 'Settings sections' })
    .getByRole('link', { name: 'Capture & prompts', exact: true })
    .click();
}

const section = (page: Page) =>
  page.getByRole('region', { name: 'Check what Google Meet shows' });
const calls = (page: Page) => page.evaluate(() => window.meetNamesTest.calls());

async function check(page: Page, name = 'Ada Park') {
  const meet = section(page);
  await meet.getByLabel('A name shown in the call').fill(name);
  await meet.getByRole('button', { name: 'Check', exact: true }).click();
}

test('the check does nothing until Check is pressed', async ({ page }) => {
  await open(page);
  const meet = section(page);
  await expect(meet).toContainText(
    'Nothing is read unless you press Check, and nothing is saved, sent or logged.',
  );
  await expect(meet).toContainText('Not available during a live session.');
  await expect(meet.getByLabel('A name shown in the call')).toHaveValue('');
  await expect(meet.getByRole('list')).toHaveCount(0);
  await expect(meet.getByRole('button')).toHaveText(['Check']);
  // Opening Settings, and this section, asked the native side nothing.
  expect(await calls(page)).toEqual([]);
  const result = await new AxeBuilder({ page })
    .include('section[aria-labelledby="meet-names-check-heading"]')
    .withTags(['wcag2a', 'wcag2aa', 'wcag21aa', 'wcag22aa'])
    .analyze();
  expect(result.violations).toEqual([]);
});

test('one press reads twice and shows the name, the changes and the time as numbers', async ({
  page,
}) => {
  await open(page);
  await check(page, '  Ada Park ');
  const list = section(page).getByRole('list', { name: 'Meet names check' });
  await expect(list.getByRole('listitem')).toHaveText([
    'Name: Found 3 times in the first reading and 2 times in the second: 4 as an element’s whole text, 1 with other words. In AXGroup × 2, AXStaticText × 2, AXImage × 1.',
    'Changes: 2 pieces of text appeared and 5 went away; 1 of them includes the name.',
    'Time: first reading 0.42 s (1,204 elements, 310 with text), second 0.38 s (1,198 elements, 307 with text).',
    'TalkQTE’s untested guess at Meet’s layout: It recognised 2 participant tiles, with 1 marked as speaking in the first reading and 0 in the second.',
  ]);
  await expect(section(page)).toContainText(
    'These four lines are all the check kept. They hold no text from the window.',
  );
  expect(await calls(page)).toEqual([
    { cmd: 'meet_names_check', args: { name: 'Ada Park' } },
  ]);
  const result = await new AxeBuilder({ page })
    .include('section[aria-labelledby="meet-names-check-heading"]')
    .withTags(['wcag2a', 'wcag2aa', 'wcag21aa', 'wcag22aa'])
    .analyze();
  expect(result.violations).toEqual([]);
});

test('a call that exposes nothing says so, and says when a reading hit its limit', async ({
  page,
}) => {
  await open(page, { mode: 'quiet' });
  await check(page);
  await expect(
    section(page)
      .getByRole('list', { name: 'Meet names check' })
      .getByRole('listitem'),
  ).toHaveText([
    'Name: Not found in either reading.',
    'Changes: Nothing changed between the two readings.',
    'Time: first reading 4.00 s (6,000 elements, 12 with text; stopped at its limit before the end), second 0.04 s (41 elements, 12 with text).',
    'TalkQTE’s untested guess at Meet’s layout: It recognised no participant tiles.',
  ]);
});

test('without the permission nothing is read, the wording is shown, and macOS is asked only on its own button', async ({
  page,
}) => {
  await open(page, { mode: 'permission' });
  await check(page);
  const meet = section(page);
  const permission = meet.getByRole('group', {
    name: 'This check needs the macOS Accessibility permission',
  });
  await expect(permission).toContainText(
    'Nothing was read. With this permission, macOS lets TalkQTE read what other apps show in their windows. TalkQTE uses it only when you press Check, only on Chrome’s front window, and only when that window shows a Google Meet call. What it reads stays on this Mac and is not saved, sent or logged.',
  );
  await expect(permission).toContainText(
    'macOS words its request as letting TalkQTE “control this computer”. TalkQTE only reads: it never clicks, types or changes anything in another app. You can turn the permission off again in System Settings → Privacy & Security → Accessibility.',
  );
  await expect(meet.getByRole('list')).toHaveCount(0);
  // The check itself did not ask macOS.
  expect((await calls(page)).map((call) => call.cmd)).toEqual([
    'meet_names_check',
  ]);
  const result = await new AxeBuilder({ page })
    .include('section[aria-labelledby="meet-names-check-heading"]')
    .withTags(['wcag2a', 'wcag2aa', 'wcag21aa', 'wcag22aa'])
    .analyze();
  expect(result.violations).toEqual([]);

  await permission
    .getByRole('button', { name: 'Ask macOS for access' })
    .click();
  await expect(permission).toContainText(
    'macOS was asked. Turn on TalkQTE in System Settings → Privacy & Security → Accessibility, then press Check again.',
  );
  expect((await calls(page)).map((call) => call.cmd)).toEqual([
    'meet_names_check',
    'meet_names_request_access',
  ]);

  // Denied, or not turned on yet: checking again reads nothing.
  await meet.getByRole('button', { name: 'Check', exact: true }).click();
  await expect(permission).toBeVisible();
  await expect(meet.getByRole('list')).toHaveCount(0);

  // Turned on in System Settings: the next press reads.
  await page.evaluate(() => window.meetNamesTest.allow());
  await meet.getByRole('button', { name: 'Check', exact: true }).click();
  await expect(
    meet.getByRole('list', { name: 'Meet names check' }),
  ).toBeVisible();
  await expect(permission).toHaveCount(0);
});

for (const [mode, text] of [
  [
    'notMeet',
    'Chrome’s front window is not showing a Google Meet call, so its text was not read. Bring the Meet tab to the front in Chrome, then check again.',
  ],
  [
    'noChrome',
    'Google Chrome is not running, so nothing was read. Join the Meet call in Chrome, then check again.',
  ],
  [
    'noWindow',
    'Chrome has no window to read. Open the Meet call in a Chrome window, then check again.',
  ],
] as const) {
  test(`${mode}: the check refuses and says what to do`, async ({ page }) => {
    await open(page, { mode });
    await check(page);
    await expect(section(page).getByRole('status')).toHaveText(text);
    await expect(section(page).getByRole('list')).toHaveCount(0);
  });
}

test('during a live session the check is refused', async ({ page }) => {
  await open(page, { mode: 'session' });
  await check(page);
  await expect(section(page).getByRole('alert')).toHaveText(
    'Not during a live session. Stop the live session, or check before you start one.',
  );
  await expect(section(page).getByRole('list')).toHaveCount(0);
});

test('a check says which step it is on and can be stopped', async ({
  page,
}) => {
  await open(page, { mode: 'hold' });
  await check(page);
  const meet = section(page);
  await expect(meet.getByRole('status')).toHaveText(
    'Now change who is talking. Reading again in 8 seconds.',
  );
  await expect(meet.getByLabel('A name shown in the call')).not.toBeEditable();
  await meet.getByRole('button', { name: 'Stop check' }).click();
  await expect(meet.getByRole('status')).toHaveText(
    'Check stopped. Nothing was kept.',
  );
  expect((await calls(page)).map((call) => call.cmd)).toEqual([
    'meet_names_check',
    'cancel_meet_names_check',
  ]);
  await expect(
    meet.getByRole('button', { name: 'Check', exact: true }),
  ).toBeVisible();
});

test('leaving Settings stops a running check', async ({ page }) => {
  await open(page, { mode: 'hold' });
  await check(page);
  await expect(section(page).getByRole('status')).toContainText(
    'Now change who is talking.',
  );
  await page.getByRole('button', { name: 'Notebook', exact: true }).click();
  await expect
    .poll(async () => (await calls(page)).map((call) => call.cmd))
    .toEqual(['meet_names_check', 'cancel_meet_names_check']);
});

test('no name means no check', async ({ page }) => {
  await open(page);
  await section(page)
    .getByRole('button', { name: 'Check', exact: true })
    .click();
  await expect(section(page).getByRole('alert')).toHaveText(
    'Enter a name shown in the call first.',
  );
  expect(await calls(page)).toEqual([]);
});

test('a reply carrying text from the window is refused, not shown', async ({
  page,
}) => {
  await open(page, { mode: 'leak' });
  await check(page);
  await expect(section(page).getByRole('alert')).toHaveText(
    'The check could not finish. Try again.',
  );
  await expect(section(page).getByRole('list')).toHaveCount(0);
  await expect(page.locator('body')).not.toContainText(MARKER);
});

test('a reading stores nothing in the page and sends no request', async ({
  page,
}) => {
  const stored = () =>
    page.evaluate(async () => ({
      local: { ...localStorage },
      session: { ...sessionStorage },
      databases: (await indexedDB.databases?.())?.map((d) => d.name) ?? [],
      cookies: document.cookie,
    }));
  await open(page);
  // Settled: whatever the notebook loads for Settings has loaded.
  await expect(section(page)).toBeVisible();
  await page.waitForLoadState('networkidle');
  const before = await stored();
  const requests: string[] = [];
  page.on('request', (request) => requests.push(request.url()));

  await check(page);
  await expect(
    section(page).getByRole('list', { name: 'Meet names check' }),
  ).toBeVisible();
  await page.waitForLoadState('networkidle');

  expect(requests).toEqual([]);
  const after = await stored();
  expect(after).toEqual(before);
  expect(JSON.stringify(after)).not.toContain('Ada Park');
});

test('Windows: the check is not offered', async ({ page }) => {
  await open(page, {}, '?platform=windows');
  await expect(
    page.getByRole('region', {
      name: 'Keep a local audio recording of each session',
    }),
  ).toBeVisible();
  await expect(section(page)).toHaveCount(0);
  await expect(page.locator('body')).not.toContainText('Google Meet shows');
  expect(await calls(page)).toEqual([]);
});

test('at 390px the check fits without sideways scrolling', async ({ page }) => {
  await page.setViewportSize({ width: 390, height: 844 });
  await open(page, { mode: 'permission' });
  await check(page);
  const meet = section(page);
  await expect(
    meet.getByRole('button', { name: 'Ask macOS for access' }),
  ).toBeVisible();
  const overflow = await meet.evaluate((el) => el.scrollWidth - el.clientWidth);
  expect(overflow).toBeLessThanOrEqual(0);
  expect(
    await page.evaluate(
      () =>
        document.documentElement.scrollWidth -
        document.documentElement.clientWidth,
    ),
  ).toBeLessThanOrEqual(0);
});
