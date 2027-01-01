// Settings in the states a person meets when something is wrong: a choice that
// could not be read or saved, a check that is waiting, an update that waits.
// Fictional data only.
import { expect, test, type Page } from '@playwright/test';
import { standIn } from './fixtures/stand-in';

async function openSection(page: Page, label: string) {
  await page.getByRole('button', { name: 'Settings', exact: true }).click();
  await page
    .getByRole('navigation', { name: 'Settings sections' })
    .getByRole('link', { name: label, exact: true })
    .click();
}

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
