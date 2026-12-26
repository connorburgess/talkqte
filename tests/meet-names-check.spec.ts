import AxeBuilder from '@axe-core/playwright';
import { expect, test, type Page } from '@playwright/test';
import { doubleClickInPlace, holdKey } from './fixtures/held-keys';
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
/** The one element a screen reader is told through. */
const status = (page: Page) => section(page).getByRole('status');

/** Waits out the half second in which a press in one place is one press. */
const pause = (page: Page) => page.waitForTimeout(650);

async function check(page: Page, name = 'Ada Park') {
  const meet = section(page);
  await meet.getByLabel('A name shown in the call').fill(name);
  await meet.getByRole('button', { name: 'Check', exact: true }).click();
}

test('the check does nothing until Check is pressed', async ({ page }) => {
  await open(page);
  const meet = section(page);
  await expect(meet).toContainText(
    'TalkQTE then reads that page’s text; nothing is saved, sent or logged.',
  );
  await expect(meet).toContainText('Nothing is read unless you press Check.');
  await expect(meet).toContainText('not available during a live session');
  await expect(meet.getByLabel('A name shown in the call')).toHaveValue('');
  await expect(meet.getByRole('list')).toHaveCount(0);
  await expect(meet.getByRole('button')).toHaveText(['Check']);
  // The element that announces is there before anything happens, empty.
  await expect(status(page)).toHaveCount(1);
  await expect(status(page)).toHaveText('');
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
  // The same element that was there from the start now holds the result.
  await expect(status(page)).toHaveCount(1);
  await expect(status(page)).toHaveText(
    'Check finished. Name: Found 3 times in the first reading and 2 times in the second: 4 as an element’s whole text, 1 with other words. In AXGroup × 2, AXStaticText × 2, AXImage × 1. Changes: 2 pieces of text appeared and 5 went away; 1 of them includes the name. Time: first reading 0.42 s (1,204 elements, 310 with text), second 0.38 s (1,198 elements, 307 with text). TalkQTE’s untested guess at Meet’s layout: It recognised 2 participant tiles, with 1 marked as speaking in the first reading and 0 in the second.',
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
    'Name: Not found in either reading. A reading was cut short, so the name may have been missed. The page before you join counts as Google Meet too, so check from inside the call.',
    'Changes: Nothing changed between the two readings. A reading was cut short, so text that seems to have appeared or gone away may only have been missed.',
    'Time: first reading 4.00 s (6,000 elements, 12 with text; stopped at its limit before the end), second 0.04 s (41 elements, 12 with text).',
    'TalkQTE’s untested guess at Meet’s layout: It recognised no participant tiles.',
  ]);
});

test('requests to Chrome that failed are counted, and the changes are not taken at face value', async ({
  page,
}) => {
  await open(page, { mode: 'gaps' });
  await check(page);
  const lines = section(page)
    .getByRole('list', { name: 'Meet names check' })
    .getByRole('listitem');
  await expect(lines.nth(1)).toHaveText(
    'Changes: 2 pieces of text appeared and 5 went away; 1 of them includes the name. A reading was cut short, so text that seems to have appeared or gone away may only have been missed.',
  );
  await expect(lines.nth(2)).toHaveText(
    'Time: first reading 0.42 s (1,204 elements, 310 with text), second 0.38 s (1,198 elements, 290 with text; 3 requests to Chrome failed or timed out, so part of the page is missing).',
  );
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
    'Nothing was read. With this permission, macOS lets TalkQTE read what other apps show in their windows. TalkQTE uses it only when you press Check and only on Chrome’s front window. It reads the page’s text only when that window shows Google Meet (meet.google.com). What it reads stays on this Mac and is not saved, sent or logged.',
  );
  await expect(permission).toContainText(
    'macOS words its request as letting TalkQTE “control this computer”. TalkQTE only reads: it never clicks or types in another app. Reading does make Chrome prepare this information, which can make Chrome use more memory and run slower for a while. You can turn the permission off again in System Settings → Privacy & Security → Accessibility.',
  );
  await expect(permission).not.toContainText('changes anything');
  await expect(permission).not.toContainText('still reports no access');
  await expect(status(page)).toHaveText(
    'This check needs the macOS Accessibility permission. Nothing was read. The details and a button to ask macOS follow.',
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
  await expect(status(page)).toHaveText(
    'macOS was asked. Turn on TalkQTE in System Settings → Privacy & Security → Accessibility, then press Check again. If macOS showed nothing, open that page yourself.',
  );
  expect((await calls(page)).map((call) => call.cmd)).toEqual([
    'meet_names_check',
    'meet_names_request_access',
  ]);

  // Denied, or not turned on yet: checking again reads nothing.
  await pause(page);
  await meet.getByRole('button', { name: 'Check', exact: true }).click();
  await expect(permission).toBeVisible();
  await expect(meet.getByRole('list')).toHaveCount(0);
  // macOS only sees the permission in a newly opened app sometimes.
  const hint =
    'macOS still reports no access. If TalkQTE is already turned on in System Settings → Privacy & Security → Accessibility, quit TalkQTE, open it again, and check again.';
  await expect(permission).toContainText(hint);
  await expect(status(page)).toContainText(hint);

  // Turned on in System Settings: the next press reads.
  await pause(page);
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
    'The page in Chrome’s front window is not on Google Meet (meet.google.com), so its text was not read. Bring the Meet tab to the front in Chrome, then check again.',
  ],
  [
    'noPage',
    'Chrome’s front window gave TalkQTE no web page to look at, so nothing was read. Bring the Meet tab to the front and check once more. If this repeats, Chrome is not showing its pages to other apps.',
  ],
  [
    'noPageAddress',
    'Chrome gave no address for the page in its front window, so TalkQTE could not tell whether it is Google Meet and did not read its text.',
  ],
  [
    'noTimeLimit',
    'macOS would not set a time limit on TalkQTE’s requests to Chrome, so nothing was read.',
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
    await expect(section(page).locator('[data-meet-names-outcome]')).toHaveText(
      text,
    );
    await expect(status(page)).toHaveText(text);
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
  await expect(status(page)).toHaveText(
    'Now change who is talking. Reading again in 8 seconds.',
  );
  await expect(meet.locator('[data-meet-names-step]')).toHaveText(
    'Now change who is talking. Reading again in 8 seconds.',
  );
  await expect(meet.getByLabel('A name shown in the call')).not.toBeEditable();
  await pause(page);
  await meet.getByRole('button', { name: 'Stop check' }).click();
  await expect(status(page)).toHaveText('Check stopped. Nothing was kept.');
  await expect(meet.locator('[data-meet-names-outcome]')).toHaveText(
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

test('Enter in the name field during a check starts no second check and loses track of nothing', async ({
  page,
}) => {
  await open(page, { mode: 'hold' });
  await check(page);
  const meet = section(page);
  await expect(status(page)).toContainText('Now change who is talking.');
  const field = meet.getByLabel('A name shown in the call');
  await field.press('Enter');
  await field.press('Enter');
  // Still one check, still running, still stoppable, and no error shown.
  await expect(meet.getByRole('button', { name: 'Stop check' })).toBeVisible();
  await expect(status(page)).toContainText('Now change who is talking.');
  await expect(meet.getByRole('alert')).toHaveCount(0);
  expect(await calls(page)).toEqual([
    { cmd: 'meet_names_check', args: { name: 'Ada Park' } },
  ]);
  // Leaving Settings still stops it.
  await page.getByRole('button', { name: 'Notebook', exact: true }).click();
  await expect
    .poll(async () => (await calls(page)).map((call) => call.cmd))
    .toEqual(['meet_names_check', 'cancel_meet_names_check']);
});

test('leaving Settings stops a running check', async ({ page }) => {
  await open(page, { mode: 'hold' });
  await check(page);
  await expect(status(page)).toContainText('Now change who is talking.');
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

test('a role that is not a system identifier is refused, not shown', async ({
  page,
}) => {
  await open(page, { mode: 'role' });
  await check(page);
  await expect(section(page).getByRole('alert')).toHaveText(
    'The check could not finish. Try again.',
  );
  await expect(section(page).getByRole('list')).toHaveCount(0);
  await expect(section(page)).not.toContainText('Salary');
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

for (const [system, query] of [
  ['Windows', '?platform=windows'],
  ['Linux', '?platform=linux'],
] as const) {
  test(`${system}: the check is not offered`, async ({ page }) => {
    await open(page, {}, query);
    await expect(
      page.getByRole('region', {
        name: 'Keep a local audio recording of each session',
      }),
    ).toBeVisible();
    await expect(section(page)).toHaveCount(0);
    await expect(page.locator('body')).not.toContainText('Google Meet shows');
    expect(await calls(page)).toEqual([]);
  });
}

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

for (const press of ['double click', 'held Enter', 'double Enter'] as const)
  test(`a ${press} on Check starts one check and does not stop it`, async ({
    page,
  }) => {
    await open(page, { mode: 'hold' });
    const meet = section(page);
    await meet.getByLabel('A name shown in the call').fill('Ada Park');
    const button = meet.getByRole('button', { name: 'Check', exact: true });
    if (press === 'double click') await doubleClickInPlace(page, button);
    else {
      await button.focus();
      if (press === 'held Enter') await holdKey(page);
      else {
        await page.keyboard.press('Enter');
        await page.keyboard.press('Enter');
      }
    }
    const stop = meet.getByRole('button', { name: 'Stop check' });
    await expect(stop).toBeVisible();
    await pause(page);
    await expect(stop).toBeVisible();
    expect(await calls(page)).toEqual([
      { cmd: 'meet_names_check', args: { name: 'Ada Park' } },
    ]);
    // A press of its own stops it.
    await stop.press('Enter');
    await expect(meet).toContainText('Check stopped. Nothing was kept.');
  });
