import { expect, test, type Page } from '@playwright/test';

// Fictional notes from the browser preview's file chooser (src/lib/preview.ts).

const panel = (page: Page) =>
  page.getByRole('region', { name: 'Prior context' });

async function importBatch(page: Page) {
  await page.goto('/?notes=batch-mixed');
  await page.locator('.context-disclosure > summary').press('Enter');
  await panel(page)
    .getByRole('button', { name: 'Add notes from files' })
    .click();
  const dialog = page.getByRole('dialog', {
    name: /Choose notes from 6 files/,
  });
  await dialog.getByRole('button', { name: 'Select all' }).click();
  await dialog.getByRole('button', { name: 'Import 4 selected' }).click();
  await expect(dialog).toBeHidden();
  await expect(panel(page).getByRole('listitem')).toHaveCount(4);
}

test('a long imported excerpt stays a few lines until the person asks for all of it', async ({
  page,
}) => {
  await importBatch(page);
  const item = panel(page)
    .getByRole('listitem')
    .filter({ hasText: 'Fictional long brief' });
  const excerpt = item.locator('.context-item-excerpt');
  const clampedHeight = (await excerpt.boundingBox())!.height;
  const lineHeight = await excerpt.evaluate((el) =>
    parseFloat(getComputedStyle(el).lineHeight),
  );
  expect(clampedHeight).toBeLessThanOrEqual(lineHeight * 4 + 1);

  const showAll = item.getByRole('button', {
    name: 'Show all of Fictional long brief',
  });
  await expect(showAll).toHaveAttribute('aria-expanded', 'false');
  await showAll.press('Enter');
  const showLess = item.getByRole('button', {
    name: 'Show less of Fictional long brief',
  });
  await expect(showLess).toHaveAttribute('aria-expanded', 'true');
  await expect(showLess).toBeFocused();
  expect((await excerpt.boundingBox())!.height).toBeGreaterThan(
    clampedHeight * 3,
  );
  await showLess.press('Enter');
  expect((await excerpt.boundingBox())!.height).toBeCloseTo(clampedHeight, 0);

  // A short excerpt has nothing more to show.
  await expect(
    panel(page)
      .getByRole('listitem')
      .filter({ hasText: 'Tool shed rota' })
      .getByRole('button', { name: /^Show / }),
  ).toHaveCount(0);
});

test('removing a note eases the list closed, and is immediate with Reduce Motion', async ({
  page,
}) => {
  await importBatch(page);
  const frame = page.locator('.context-list-frame');
  const remove = (title: string) =>
    panel(page)
      .getByRole('button', { name: `Remove ${title} (Unknown date)` })
      .click();
  // Importing eased the list open; let it settle first.
  const settled = () =>
    expect
      .poll(() => frame.evaluate((el) => el.getAnimations().length))
      .toBe(0);
  await settled();
  const before = (await frame.boundingBox())!.height;
  await remove('Fictional long brief');
  await expect(panel(page).getByRole('listitem')).toHaveCount(3);
  expect(
    await frame.evaluate((el) =>
      el.getAnimations().some((a) => a.playState === 'running'),
    ),
  ).toBe(true);
  await settled();
  const after = (await frame.boundingBox())!.height;
  expect(after).toBeLessThan(before);
  await expect(frame).not.toHaveCSS('overflow', 'clip');

  await page.emulateMedia({ reducedMotion: 'reduce' });
  await panel(page)
    .getByRole('listitem')
    .filter({ hasText: 'Fictional note from alpha file.' })
    .getByRole('button', { name: /^Remove/ })
    .click();
  await expect(panel(page).getByRole('listitem')).toHaveCount(2);
  expect(await frame.evaluate((el) => el.getAnimations().length)).toBe(0);
});

test('in a small window, refused files lead and the notes and Import stay in view', async ({
  page,
}) => {
  await page.setViewportSize({ width: 390, height: 700 });
  await page.goto('/?notes=batch-mixed');
  await page.locator('.context-disclosure > summary').press('Enter');
  await panel(page)
    .getByRole('button', { name: 'Add notes from files' })
    .click();
  const dialog = page.getByRole('dialog', {
    name: /Choose notes from 6 files/,
  });
  const results = dialog
    .getByRole('list', { name: 'Selected file results' })
    .getByRole('listitem');
  await expect(results.nth(0)).toContainText('Agenda.pdf · Not read');
  await expect(results.nth(1)).toContainText('Oversized.txt · Not read');
  await expect(results.nth(2)).toContainText('Long brief.md · 1 note ready');

  const viewport = page.viewportSize()!;
  const inView = async (name: RegExp | string) => {
    const box = (await dialog
      .getByRole(typeof name === 'string' ? 'button' : 'checkbox', { name })
      .boundingBox())!;
    expect(box.y).toBeGreaterThanOrEqual(0);
    expect(box.y + box.height).toBeLessThanOrEqual(viewport.height);
  };
  await inView(/Fictional long brief/);
  await inView('Import selected');
  await inView('Cancel');
  expect(
    await page.evaluate(
      () =>
        document.documentElement.scrollWidth -
        document.documentElement.clientWidth,
    ),
  ).toBe(0);
});
