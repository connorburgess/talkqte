// Settings in the states a person meets when something is wrong: a choice that
// could not be read or saved, a check that is waiting, an update that waits.
// Fictional data only.
import { expect, test, type Page } from '@playwright/test';
import { standIn, startLive } from './fixtures/stand-in';

async function openSection(page: Page, label: string) {
  await page.getByRole('button', { name: 'Settings', exact: true }).click();
  await page
    .getByRole('navigation', { name: 'Settings sections' })
    .getByRole('link', { name: label, exact: true })
    .click();
}

const region = (page: Page, name: string) =>
  page.getByRole('region', { name, exact: true });

test.describe('on a touch screen', () => {
  test.use({ hasTouch: true, viewport: { width: 390, height: 844 } });

  test('the switch for reading the meeting window is a 44px target and a tap at its edge turns it off', async ({
    page,
  }) => {
    await page.addInitScript(() => {
      Object.assign(window, {
        standInScreenReading: { on: true, access: 'granted' },
      });
    });
    await standIn(page, '/?live&keys=set');
    await openSection(page, 'Capture & prompts');
    const toggle = page.getByRole('switch', {
      name: 'Read the meeting window',
      exact: true,
    });
    await expect(toggle).toBeChecked();
    const target = page.locator('label.switch-target', { has: toggle });
    const box = (await target.boundingBox())!;
    expect(box.width).toBeGreaterThanOrEqual(44);
    expect(box.height).toBeGreaterThanOrEqual(44);
    await target.tap({ position: { x: box.width - 3, y: box.height - 3 } });
    await expect(toggle).not.toBeChecked();
  });
});

test('a paused update names what it waits for', async ({ page }) => {
  await standIn(page, '/?live&keys=set');
  await openSection(page, 'Privacy & setup');
  const updates = region(page, 'Updates');
  const paused = updates.locator('.update-paused');
  await expect(
    updates.getByRole('button', { name: 'Check for updates' }),
  ).toBeEnabled();
  await expect(paused).toHaveCount(0);

  await page.evaluate(() =>
    window.microphoneTest.send({ status: 'listening', canStart: false }),
  );
  await expect(paused).toHaveText(
    'Update paused while the microphone is in use',
  );
  await page.evaluate(() =>
    window.microphoneTest.send({ status: 'off', canStart: true }),
  );
  await expect(paused).toHaveCount(0);
  await startLive(page);
  await expect(paused).toHaveText('Update paused until this session ends');
});

test('a copy that is not set up for updates never says one is paused', async ({
  page,
}) => {
  await page.addInitScript(() => {
    Object.assign(window, { standInUpdates: { configured: false } });
  });
  await standIn(page, '/?live&keys=set');
  await startLive(page);
  await openSection(page, 'Privacy & setup');
  const updates = region(page, 'Updates');
  await expect(updates).toContainText('Automatic updates are not set up');
  await expect(updates).not.toContainText('paused');
});
