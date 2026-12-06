// The dock's Live list control says when the list is not running: off for
// this session, paused with cues, or stopped. Rust sends the state with the
// companion snapshot (engine::live_list::dock_list_state, tested there);
// these tests publish fictional lists through the stand-in fixture. No
// microphone, provider or network request is involved.
import AxeBuilder from '@axe-core/playwright';
import { expect, test, type Page } from '@playwright/test';
import type {} from './fixtures/native-microphone';
import type { ListItem, LiveList } from '../src/lib/types';

function serveFixture(page: Page) {
  return page.route('**/*', async (route) => {
    if (route.request().resourceType() !== 'document') return route.continue();
    const response = await route.fetch();
    await route.fulfill({
      response,
      body: (await response.text()).replace(
        '/src/main.tsx',
        '/tests/fixtures/native-microphone.ts',
      ),
    });
  });
}

async function openCompanion(page: Page) {
  await page.emulateMedia({ reducedMotion: 'reduce' });
  await page.setViewportSize({ width: 320, height: 76 });
  await serveFixture(page);
  await page.goto('/?window=cue&live');
  await page.waitForFunction(() => !!window.liveTest);
  await page.evaluate(() => window.liveTest.start());
}

async function violations(page: Page) {
  const axe = await new AxeBuilder({ page })
    .withTags(['wcag2a', 'wcag2aa', 'wcag21aa', 'wcag22aa', 'best-practice'])
    .disableRules(['color-contrast'])
    .analyze();
  return axe.violations;
}

const list = (phase: LiveList['phase'], stopReason?: string): LiveList => ({
  phase,
  updatedAtMs: 130_000,
  ...(stopReason ? { stopReason } : {}),
  // As shipped, the list keeps topics only.
  sections: ['topic'],
  items: [
    {
      id: 'D1',
      section: 'topic',
      text: 'Fictional: seed tray labels',
      state: 'open',
      addedAtMs: 120_000,
      changedAtMs: 120_000,
      citations: [],
    } as ListItem,
  ],
});

const control = (page: Page) =>
  page.locator('header.companion-bar .companion-list-toggle');

test('a session without the live list shows no list control and keeps the 320×76 bar', async ({
  page,
}) => {
  await openCompanion(page);
  await expect(page.locator('header.companion-bar')).toBeVisible();
  await expect(control(page)).toHaveCount(0);
  const bar = await page.locator('header.companion-bar').boundingBox();
  expect(bar!.width).toBeLessThanOrEqual(320);
  expect(bar!.height).toBeLessThanOrEqual(76);
  expect(await violations(page)).toEqual([]);
});

for (const [phase, name, description, status, stopReason] of [
  [
    'off',
    'Live list, off for this session',
    'Live list off for this session; cues carry on. Show the list',
    'List off for this session · cues carry on',
    undefined,
  ],
  [
    'paused',
    'Live list, paused with cues',
    'Live list paused while cues are off. Show the list',
    'List paused while cues are off',
    undefined,
  ],
  [
    'stopped',
    'Live list, stopped',
    'Live list stopped: the provider refused the API key. Show the list',
    'List stopped: the provider refused the API key.',
    'the provider refused the API key.',
  ],
] as const) {
  test(`a list ${phase} reads as ${phase} on the dock, without a count, and its peek says why`, async ({
    page,
  }) => {
    await openCompanion(page);
    await page.evaluate(
      (value) =>
        window.liveTest.publish({ liveList: value, elapsedMs: 150_000 }),
      list('updated'),
    );
    await expect(control(page)).toHaveAccessibleName('Live list, 1 new item');

    await page.evaluate(
      (value) =>
        window.liveTest.publish({ liveList: value, elapsedMs: 150_000 }),
      list(phase, stopReason),
    );
    const button = control(page);
    await expect(button).toHaveAccessibleName(name);
    await expect(button).toHaveAccessibleDescription(description);
    await expect(button).toHaveAttribute('data-list-state', phase);
    await expect(button).toHaveClass(/is-quiet/);
    // No count pill: the state mark sits in its place, inside the slot.
    await expect(button.locator('.companion-transcript-count')).toHaveCount(0);
    const mark = button.locator('.companion-list-state');
    await expect(mark).toBeVisible();
    const slot = (await button.boundingBox())!;
    const box = (await mark.boundingBox())!;
    expect(slot.width).toBeGreaterThanOrEqual(44);
    expect(slot.height).toBeGreaterThanOrEqual(44);
    expect(box.x).toBeGreaterThanOrEqual(slot.x);
    expect(box.y).toBeGreaterThanOrEqual(slot.y);
    expect(box.x + box.width).toBeLessThanOrEqual(slot.x + slot.width);
    expect(box.y + box.height).toBeLessThanOrEqual(slot.y + slot.height);
    // The resting bar stays 320×76.
    const bar = (await page.locator('header.companion-bar').boundingBox())!;
    expect(bar.width).toBeLessThanOrEqual(320);
    expect(bar.height).toBeLessThanOrEqual(76);
    expect(await violations(page)).toEqual([]);

    // The peek still opens and shows the notebook's status line.
    await page.setViewportSize({ width: 320, height: 232 });
    await button.click();
    const peek = page.getByRole('region', { name: 'Live list' });
    await expect(peek).toBeVisible();
    await expect(peek.locator('.companion-list-status')).toHaveText(status);
    await expect(peek).toContainText('Fictional: seed tray labels');
    await expect(button).toHaveAttribute('aria-expanded', 'true');
    await expect(button).toHaveAccessibleName(name);
    expect(await violations(page)).toEqual([]);

    // Back on, the count returns in place of the state.
    await peek.getByRole('button', { name: 'Close live list' }).click();
    await expect(peek).toHaveCount(0);
    await expect(button).toBeFocused();
    const back = list('updated');
    back.items[0].changedAtMs = 140_000;
    await page.evaluate(
      (value) =>
        window.liveTest.publish({ liveList: value, elapsedMs: 150_000 }),
      back,
    );
    await expect(button).toHaveAccessibleName('Live list, 1 new item');
    await expect(button.locator('.companion-list-state')).toHaveCount(0);
    await expect(button).not.toHaveClass(/is-quiet/);
  });
}
