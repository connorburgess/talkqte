import { expect, test, type Locator, type Page } from '@playwright/test';
import { overflowWhenResized } from './fixtures/painted-overflow';
import { standIn } from './fixtures/stand-in';

const size = async (locator: Locator) => (await locator.boundingBox())!.width;

async function drag(page: Page, divider: Locator, distance: number) {
  await divider.scrollIntoViewIfNeeded();
  const box = (await divider.boundingBox())!;
  await page.mouse.move(
    box.x + box.width / 2,
    box.y + Math.min(100, box.height / 2),
  );
  await page.mouse.down();
  await page.mouse.move(
    box.x + box.width / 2 + distance,
    box.y + Math.min(100, box.height / 2),
    { steps: 6 },
  );
}

async function noOverflow(page: Page) {
  // Viewport changes can return before the measured panel widths settle.
  await expect
    .poll(
      () =>
        page.evaluate(() => document.documentElement.scrollWidth - innerWidth),
      { message: 'Resized panels fit the viewport', timeout: 1000 },
    )
    .toBeLessThanOrEqual(0);
}

test.beforeEach(async ({ page }) => {
  await page.goto('/');
  await expect(
    page.getByRole('heading', { name: 'No session yet', level: 1 }),
  ).toBeVisible();
  await expect(
    page.getByRole('separator', { name: 'Sidebar', exact: true }),
  ).toBeVisible();
});

test('dragging the notebook boundary changes width without losing notes', async ({
  page,
}) => {
  const list = page.getByRole('complementary', { name: 'Notebook navigation' });
  const notes = page.locator('#notes-panel textarea');
  await notes.fill('Fictional garden meeting: confirm the seed delivery.');
  const before = await size(list);
  await drag(
    page,
    page.getByRole('separator', { name: 'Sidebar', exact: true }),
    64,
  );
  await page.mouse.up();
  await expect.poll(() => size(list)).toBe(before + 64);
  await expect(notes).toHaveValue(
    'Fictional garden meeting: confirm the seed delivery.',
  );
  await noOverflow(page);
});

test('notes and cue widths share available space and stop at readable limits', async ({
  page,
}) => {
  const divider = page.getByRole('separator', {
    name: 'Notes and transcript',
    exact: true,
  });
  const notes = page.locator('#meeting-editor');
  const cue = page.getByRole('complementary', { name: 'Question companion' });
  const before = await size(notes);
  const cueBefore = await size(cue);
  expect(Math.abs(before - cueBefore)).toBeLessThanOrEqual(1);
  await drag(page, divider, 54);
  await page.mouse.up();
  await expect.poll(() => size(notes)).toBe(before + 54);
  expect(await size(cue)).toBeCloseTo(cueBefore - 54, 0);
  await drag(page, divider, 600);
  await page.mouse.up();
  expect(await size(cue)).toBeGreaterThanOrEqual(290);
  await drag(page, divider, -900);
  await page.mouse.up();
  expect(await size(notes)).toBe(260);
  await noOverflow(page);
});

test('default columns stay equal across wide sizes and return after narrow stacking', async ({
  page,
}) => {
  for (const width of [1440, 1320, 1100]) {
    await page.setViewportSize({ width, height: 880 });
    await expect
      .poll(async () => {
        return Math.abs(
          (await size(page.locator('#meeting-editor'))) -
            (await size(
              page.getByRole('complementary', { name: 'Question companion' }),
            )),
        );
      })
      .toBeLessThanOrEqual(1);
    await noOverflow(page);
  }
  await page.setViewportSize({ width: 375, height: 880 });
  await expect(page.getByRole('separator')).toHaveCount(0);
  await noOverflow(page);
  await page.setViewportSize({ width: 1320, height: 880 });
  await expect
    .poll(async () =>
      Math.abs(
        (await size(page.locator('#meeting-editor'))) -
          (await size(
            page.getByRole('complementary', { name: 'Question companion' }),
          )),
      ),
    )
    .toBeLessThanOrEqual(1);
});

test('the first frame after the window narrows already fits', async ({
  page,
}) => {
  expect(await overflowWhenResized(page, { width: 420, height: 880 })).toEqual({
    firstFrame: 0,
    settled: 0,
  });
});

test('a saved custom split survives loading and dragging; reset restores equal columns', async ({
  page,
}) => {
  await page.addInitScript(() => {
    Object.assign(window, {
      standInSavedSettings: {
        panels: JSON.parse(
          sessionStorage.getItem('fictional-panel-sizes') ?? 'null',
        ) ?? { sidebarWidth: null, notesRatio: 0.6 },
      },
    });
  });
  await standIn(page);
  const notes = page.locator('#meeting-editor');
  const divider = page.getByRole('separator', { name: 'Notes and transcript' });
  const available = (await size(page.locator('.notebook-grid'))) - 28;
  await expect.poll(() => size(notes)).toBe(Math.round(available * 0.6));
  await page.waitForTimeout(600);
  expect(
    (await page.evaluate(() => window.captureTest.savedSettings())).panelWrites,
  ).toBe(0);
  const before = await size(notes);
  await drag(page, divider, -40);
  await page.mouse.up();
  await expect.poll(() => size(notes)).toBe(before - 40);
  const ratio = (before - 40) / available;
  await expect
    .poll(
      async () =>
        (await page.evaluate(() => window.captureTest.savedSettings())).panels
          .notesRatio,
    )
    .toBe(ratio);
  // Reopen with precisely what the mock settings command saved, rather than
  // exercising browser-preview reload (which intentionally saves nothing).
  await page.evaluate(() =>
    sessionStorage.setItem(
      'fictional-panel-sizes',
      JSON.stringify(window.captureTest.savedSettings().panels),
    ),
  );
  await page.reload();
  await expect.poll(() => size(notes)).toBe(before - 40);
  await page.waitForTimeout(600);
  expect(
    (await page.evaluate(() => window.captureTest.savedSettings())).panelWrites,
  ).toBe(0);
  await page.getByRole('button', { name: 'Settings', exact: true }).click();
  await page
    .getByRole('navigation', { name: 'Settings sections' })
    .getByRole('link', { name: 'Meetings & storage', exact: true })
    .click();
  await page.getByRole('button', { name: 'Reset panel sizes' }).click();
  await expect
    .poll(
      async () =>
        (await page.evaluate(() => window.captureTest.savedSettings())).panels
          .notesRatio,
    )
    .toBeNull();
  await page.getByRole('button', { name: 'Notebook', exact: true }).click();
  await expect
    .poll(async () =>
      Math.abs(
        (await size(notes)) -
          (await size(
            page.getByRole('complementary', { name: 'Question companion' }),
          )),
      ),
    )
    .toBeLessThanOrEqual(1);
});

test('keyboard resizing exposes the current width and limits', async ({
  page,
}) => {
  for (const name of ['Sidebar', 'Notes and transcript']) {
    const divider = page.getByRole('separator', { name, exact: true });
    await divider.focus();
    const initial = Number(await divider.getAttribute('aria-valuenow'));
    const maximum = Number(await divider.getAttribute('aria-valuemax'));
    await divider.press('ArrowRight');
    await expect(divider).toHaveAttribute(
      'aria-valuenow',
      String(Math.min(initial + 16, maximum)),
    );
    await divider.press('Home');
    await expect(divider).toHaveAttribute(
      'aria-valuenow',
      (await divider.getAttribute('aria-valuemin'))!,
    );
    await divider.press('End');
    await expect(divider).toHaveAttribute(
      'aria-valuenow',
      (await divider.getAttribute('aria-valuemax'))!,
    );
    await expect(divider).toBeFocused();
  }
  await noOverflow(page);
});

test('the first frame after the sidebar resizes already has the final note and cue widths', async ({
  page,
}) => {
  const sidebar = page.getByRole('separator', { name: 'Sidebar', exact: true });
  await sidebar.press('Home');
  await expect(sidebar).toHaveAttribute('aria-valuenow', '200');
  const shown = await page.evaluateHandle(async () => {
    const grid = document.querySelector('.notebook-grid')!;
    const divider = grid.querySelector('.content-divider')!;
    const widths = () => ({
      notes: document.querySelector('#meeting-editor')!.clientWidth,
      cues: grid.querySelector('.companion')!.clientWidth,
      announced: divider.getAttribute('aria-valuenow'),
      limit: divider.getAttribute('aria-valuemax'),
    });
    const frame = () => new Promise(requestAnimationFrame);
    await frame();
    await frame();
    const before = { grid: grid.clientWidth, ...widths() };
    // Runs after layout and the app's own observer, just before the frame is
    // shown.
    const first = new Promise<ReturnType<typeof widths>>((resolve) => {
      const observer = new ResizeObserver(() => {
        if (grid.clientWidth === before.grid) return;
        observer.disconnect();
        resolve(widths());
      });
      observer.observe(grid);
    });
    return {
      before,
      frames: first.then(async (firstFrame) => {
        await frame();
        await frame();
        return { firstFrame, settled: widths() };
      }),
    };
  });
  await sidebar.press('End');
  const { before, firstFrame, settled } = await shown.evaluate(
    async ({ before, frames }) => ({ before, ...(await frames) }),
  );
  expect(settled.notes).toBeLessThan(before.notes);
  expect(firstFrame).toEqual(settled);
});

test('Escape cancels a drag and a released pointer cannot keep resizing', async ({
  page,
}) => {
  const divider = page.getByRole('separator', {
    name: 'Sidebar',
    exact: true,
  });
  const list = page.getByRole('complementary', { name: 'Notebook navigation' });
  const before = await size(list);
  await drag(page, divider, 80);
  await expect.poll(() => size(list)).toBe(before + 80);
  await page.keyboard.press('Escape');
  await page.mouse.up();
  await expect.poll(() => size(list)).toBe(before);
  await page.mouse.move(900, 150);
  expect(await size(list)).toBe(before);
});

test('a cancelled pointer restores the width and releases the drag', async ({
  page,
}) => {
  const divider = page.getByRole('separator', {
    name: 'Sidebar',
    exact: true,
  });
  await divider.evaluate((el) =>
    el.addEventListener(
      'pointerdown',
      (event) => {
        el.setAttribute(
          'data-test-pointer-id',
          String((event as PointerEvent).pointerId),
        );
      },
      { once: true },
    ),
  );
  const before = await divider.getAttribute('aria-valuenow');
  await drag(page, divider, 60);
  const pointerId = Number(await divider.getAttribute('data-test-pointer-id'));
  await divider.dispatchEvent('pointercancel', { pointerId });
  await expect(divider).toHaveAttribute('aria-valuenow', before!);
  await page.mouse.move(900, 150);
  await page.mouse.up();
  await expect(divider).toHaveAttribute('aria-valuenow', before!);
});

test('panel widths survive Settings navigation, Reset panel sizes in Settings restores defaults, and widths forget on reload', async ({
  page,
}) => {
  const divider = page.getByRole('separator', {
    name: 'Sidebar',
    exact: true,
  });
  await divider.press('End');
  await page
    .getByRole('button', { name: 'Settings', exact: true })
    .press('Enter');
  await expect(page.getByRole('separator')).toHaveCount(0);
  await page
    .getByRole('button', { name: 'Notebook', exact: true })
    .press('Enter');
  await expect(divider).toHaveAttribute('aria-valuenow', '400');
  await page
    .getByRole('button', { name: 'Settings', exact: true })
    .press('Enter');
  await page
    .getByRole('navigation', { name: 'Settings sections' })
    .getByRole('link', { name: 'Meetings & storage', exact: true })
    .click();
  await page.getByRole('button', { name: 'Reset panel sizes' }).press('Enter');
  await page
    .getByRole('button', { name: 'Notebook', exact: true })
    .press('Enter');
  await expect(divider).toHaveAttribute('aria-valuenow', '248');
  await divider.press('End');
  await page.reload();
  await expect(divider).toHaveAttribute('aria-valuenow', '248');
});

test('narrow windows stack panels without overflow and restore preferred widths when widened', async ({
  page,
}) => {
  await page.emulateMedia({ reducedMotion: 'reduce' });
  const listDivider = page.getByRole('separator', {
    name: 'Sidebar',
    exact: true,
  });
  await listDivider.press('End');
  const notes = page.locator('#notes-panel textarea');
  await notes.fill('Fictional note stays while arranging the notebook.');
  for (const width of [1150, 1000, 880, 600, 375]) {
    await page.setViewportSize({ width, height: 800 });
    // The sidebar stops resizing below 1000 px. Notes and the question
    // stack only once their container cannot fit both side by side.
    if (width < 1000) await expect(listDivider).toHaveCount(0);
    if (width <= 760) await expect(page.getByRole('separator')).toHaveCount(0);
    await noOverflow(page);
    await expect(notes).toHaveValue(
      'Fictional note stays while arranging the notebook.',
    );
  }
  await page.setViewportSize({ width: 1320, height: 880 });
  await expect(listDivider).toHaveAttribute('aria-valuenow', '400');
  await expect(
    page.getByRole('separator', { name: 'Notes and transcript' }),
  ).toBeVisible();
  await noOverflow(page);
});
