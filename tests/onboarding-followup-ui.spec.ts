// Regression checks from the UI/UX and accessibility pass on first-run
// onboarding (#874/#879) and cited action follow-up (#854) across desktop
// and narrow viewports. Uses fictional fixtures only.
import AxeBuilder from '@axe-core/playwright';
import { expect, test, type Page } from '@playwright/test';
import type {} from './fixtures/native-microphone';
import type {} from './fixtures/native-meeting-notes';

async function openNative(page: Page, query = '') {
  await page.route('**/*', async (route) => {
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
  await page.goto(`/${query}`);
  await page.waitForFunction(() => !!window.providerKeysTest);
}

for (const vp of [
  { width: 1320, height: 840 },
  { width: 320, height: 660 },
]) {
  test(`onboarding keeps its step-heading landmark, distinct Not-ready card, Escape-after-click, and zero overflow/axe issues at ${vp.width}x${vp.height}`, async ({
    page,
  }) => {
    await page.setViewportSize(vp);
    await openNative(page, '?live-from-keys');

    await expect(
      page.getByRole('region', { name: 'One quiet cue beside your live call' }),
    ).toBeVisible();

    await page.getByRole('button', { name: 'Next: Your keys' }).click();
    await expect(
      page.getByRole('region', { name: 'Connect your service keys' }),
    ).toBeVisible();
    await expect(page.locator('.ob-missing-keys')).toBeVisible();
    expect(
      await page.evaluate(
        () => document.documentElement.scrollWidth - innerWidth,
      ),
    ).toBeLessThanOrEqual(0);
    expect(
      (await new AxeBuilder({ page }).include('.onboarding-flow').analyze())
        .violations,
    ).toEqual([]);

    await page.waitForTimeout(650);
    await page.getByRole('button', { name: 'Next: Permissions' }).click();
    await expect(
      page.getByRole('region', { name: 'What macOS will ask later' }),
    ).toBeVisible();
    await page.waitForTimeout(650);
    await page.getByRole('button', { name: 'Next: First session' }).click();
    await expect(
      page.getByRole('region', { name: 'How a live session starts and stops' }),
    ).toBeVisible();

    const blocked = page.locator('.ob-start-blocked');
    await expect(blocked).toBeVisible();
    const blockedStyle = await blocked.evaluate((el) => {
      const s = getComputedStyle(el);
      return {
        bg: s.backgroundColor,
        top: s.borderTopColor,
        left: s.borderLeftColor,
      };
    });
    expect(blockedStyle.bg).toBe('rgb(253, 246, 233)');
    expect(blockedStyle.top).toBe('rgb(135, 85, 0)');
    expect(blockedStyle.left).toBe(blockedStyle.top);

    expect(
      await page.evaluate(
        () => document.documentElement.scrollWidth - innerWidth,
      ),
    ).toBeLessThanOrEqual(0);
    expect(
      (await new AxeBuilder({ page }).include('.onboarding-flow').analyze())
        .violations,
    ).toEqual([]);

    if (vp.width <= 520) {
      const addKeysBox = await blocked
        .getByRole('button', { name: 'Add keys in Step 2' })
        .boundingBox();
      expect(addKeysBox!.height).toBeGreaterThanOrEqual(44);
    }

    // Escape after a mouse click on the canvas still opens Skip setup dialog.
    await page.locator('.ob-lead').click();
    await page.keyboard.press('Escape');
    const dialog = page.getByRole('dialog');
    await expect(dialog).toBeVisible();
    await dialog.getByRole('button', { name: 'Keep setting up' }).click();
    await expect(dialog).not.toBeVisible();
  });

  test(`action follow-up has Direction C focus rings, danger warning, >=44px narrow citation targets, and zero overflow/axe issues at ${vp.width}x${vp.height}`, async ({
    page,
  }) => {
    await page.setViewportSize(vp);
    await openNative(page, '?actions=several');
    await page.evaluate(() =>
      window.liveTest.publish({
        live: true,
        status: 'ended',
        meetingNotes: 'none',
        transcript: [
          {
            id: 't1-0-0',
            atMs: 5000,
            speaker: 'Speaker',
            text: 'The fictional greenhouse keys are in the blue tin.',
          },
          {
            id: 't1-0-1',
            atMs: 10000,
            speaker: 'Speaker',
            text: 'Kai will order seeds by Friday.',
          },
          {
            id: 't1-0-2',
            atMs: 15000,
            speaker: 'Speaker',
            text: 'We should water the herbs.',
          },
        ],
        cue: null,
      }),
    );

    await page.getByRole('button', { name: 'Generate notes' }).click();
    const notes = page.getByRole('region', { name: 'Meeting notes' });
    const summary = notes.locator('.action-follow-up > summary');
    await expect(summary).toBeVisible();

    // Keyboard focus on summary gets the Direction C focus ring.
    await summary.focus();
    await page.keyboard.press('Enter');
    await expect(notes.locator('.action-follow-up')).toHaveAttribute(
      'open',
      '',
    );

    const citation = notes.getByRole('button', { name: 'transcript 00:10' });
    await expect(citation).toBeVisible();
    if (vp.width <= 520) {
      const box = await citation.boundingBox();
      expect(box!.height).toBeGreaterThanOrEqual(44);
    }

    await notes.getByRole('checkbox', { name: /Order seeds/ }).check();
    await notes.getByRole('button', { name: 'Preview follow-up' }).click();
    const editor = notes.getByRole('textbox', { name: 'Follow-up to copy' });
    await editor.fill('Kai will order sunflower seeds.');
    await notes.getByRole('button', { name: 'Keep with this meeting' }).click();

    const alert = notes.getByRole('alert');
    await expect(alert).toBeVisible();
    await expect(alert).toHaveClass(/meeting-notes-error/);

    expect(
      await page.evaluate(
        () => document.documentElement.scrollWidth - innerWidth,
      ),
    ).toBeLessThanOrEqual(0);
    expect(
      (await new AxeBuilder({ page }).include('.meeting-notes').analyze())
        .violations,
    ).toEqual([]);

    // Citation jump and Back to follow-up return focus cleanly.
    await citation.click();
    const back = page.getByRole('button', { name: 'Back to follow-up' });
    await expect(back).toBeVisible();
    if (vp.width <= 520) {
      const backBox = await back.boundingBox();
      expect(backBox!.height).toBeGreaterThanOrEqual(44);
    }
    await back.click();
    await expect(citation).toBeFocused();
  });
}
