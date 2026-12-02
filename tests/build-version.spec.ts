import { test, expect } from '@playwright/test';

const info = {
  version: '0.1.0',
  commit: '1234567890abcdef1234567890abcdef12345678',
  dirty: false,
  profile: 'debug',
  target: 'fictional-test-target',
  sourceDateEpoch: null,
};

async function mount(
  page: import('@playwright/test').Page,
  value: unknown,
  reject = false,
  options?: { updateVersion?: string | null; trackClicks?: boolean },
) {
  await page.goto('/');
  await page.evaluate(
    async ({ value, reject, options }) => {
      (
        window as unknown as { buildVersionClicks?: number }
      ).buildVersionClicks = 0;
      document.body.innerHTML =
        '<main id="version-fixture" style="width:180px"></main>';
      const fixturePath = '/tests/fixtures/build-version.tsx';
      const { mountBuildVersion } = await import(fixturePath);
      mountBuildVersion(
        document.getElementById('version-fixture')!,
        value,
        reject,
        {
          updateVersion: options?.updateVersion ?? null,
          onOpenUpdates: options?.trackClicks
            ? () => {
                const win = window as unknown as { buildVersionClicks: number };
                win.buildVersionClicks = (win.buildVersionClicks ?? 0) + 1;
              }
            : undefined,
        },
      );
    },
    { value, reject, options },
  );
}

test('quiet footer at rest has no interactive disclosure and avoids overflow', async ({
  page,
}) => {
  await mount(page, info);
  await expect(page.locator('.build-version')).toContainText('0.1.0 · 1234567');
  await expect(page.locator('details, summary, button')).toHaveCount(0);
  expect(
    await page
      .locator('#version-fixture')
      .evaluate((el) => el.scrollWidth <= el.clientWidth),
  ).toBe(true);

  await mount(page, {
    ...info,
    commit: 'abcdef0123456789abcdef0123456789abcdef01',
    dirty: true,
  });
  await expect(page.locator('.build-version')).toContainText(
    '0.1.0 · abcdef0 · modified',
  );
  await expect(page.locator('details, summary, button')).toHaveCount(0);
});

test('preview, unavailable, and unknown source states render calmly without update controls', async ({
  page,
}) => {
  await mount(page, null);
  await expect(page.getByText('Browser preview')).toBeVisible();
  await expect(page.locator('details, summary, button')).toHaveCount(0);

  await mount(page, null, true);
  await expect(page.getByText('Build identity unavailable')).toBeVisible();
  await expect(page.locator('details, summary, button')).toHaveCount(0);

  await mount(page, {
    ...info,
    commit: 'unknown',
    dirty: null,
    sourceDateEpoch: 0,
  });
  await expect(page.locator('.build-version')).toContainText(
    '0.1.0 · unknown source · changes unknown',
  );
  await expect(page.locator('details, summary, button')).toHaveCount(0);
});

test('when an update is available, the footer shows a clickable uniform-bordered signal', async ({
  page,
}) => {
  await mount(page, info, false, {
    updateVersion: '0.2.0',
    trackClicks: true,
  });
  await expect(page.locator('.build-version')).toContainText('0.1.0 · 1234567');
  const signal = page.getByRole('button', {
    name: 'Update · v0.2.0',
    exact: true,
  });
  await expect(signal).toBeVisible();
  await expect(signal).toContainText('Update · v0.2.0');
  expect(
    await page
      .locator('#version-fixture')
      .evaluate((el) => el.scrollWidth <= el.clientWidth),
  ).toBe(true);

  await signal.focus();
  await page.keyboard.press('Enter');
  expect(
    await page.evaluate(
      () =>
        (window as unknown as { buildVersionClicks: number })
          .buildVersionClicks,
    ),
  ).toBe(1);
});
