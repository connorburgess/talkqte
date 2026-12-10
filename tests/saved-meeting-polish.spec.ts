import { expect, test, type Page } from '@playwright/test';
import type {} from './fixtures/native-microphone';
import type {} from './fixtures/native-meeting-history';

// A saved meeting's Cues shown list, export source wording and narrow export
// actions. Every meeting here is fictional.

async function openSaved(page: Page) {
  await page.addInitScript(() => {
    const win = window as typeof window & { standInMeetings?: unknown[] };
    win.standInMeetings = [
      {
        title: 'Fictional greenhouse sensor review',
        startedAtMs: Date.UTC(2026, 4, 15, 14, 0),
        durationMs: 120_000,
        sources: 'both',
        notes: '',
        transcript: [
          {
            atMs: 5_000,
            label: 'them',
            text: 'Do you have the brass gauge from the workshop?',
          },
          {
            atMs: 11_000,
            label: 'them',
            text: 'We can swap that sensor before Friday.',
          },
        ],
        cues: [
          {
            atMs: 6_000,
            kind: 'Asked you',
            question: 'Do you have the brass gauge?',
            evidence: 'Do you have the brass gauge from the workshop?',
          },
          {
            atMs: 12_000,
            kind: 'You could ask',
            question: 'Who signs off on the Friday sensor swap?',
            evidence: 'We can swap that sensor before Friday.',
          },
        ],
      },
    ];
  });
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
  await page.goto('/?keys=set');
  await page.getByRole('button', { name: 'Meetings', exact: true }).click();
  await page
    .getByRole('button', { name: /^Fictional greenhouse sensor review/ })
    .click();
}

test('an Asked you cue in Cues shown keeps its tint, full amber border and @ mark', async ({
  page,
}) => {
  await openSaved(page);
  const items = page.locator('.history-cue-item');
  await expect(items).toHaveCount(2);

  const asked = items.filter({ hasText: 'Do you have the brass gauge?' });
  await expect(asked).toHaveClass(/is-asked/);
  await expect(asked.locator('.history-cue-head')).toContainText('@ Asked you');
  const askedStyle = await asked.evaluate((el) => {
    const s = getComputedStyle(el);
    return {
      bg: s.backgroundColor,
      top: s.borderTopColor,
      left: s.borderLeftColor,
      right: s.borderRightColor,
      bottom: s.borderBottomColor,
      width: s.borderTopWidth,
    };
  });
  // Warm tint and an amber ink border on every side (1.5px, which Chromium
  // snaps to whole device pixels).
  expect(askedStyle.bg).toBe('rgb(253, 246, 233)');
  expect(parseFloat(askedStyle.width)).toBeGreaterThanOrEqual(1);
  for (const side of ['top', 'left', 'right', 'bottom'] as const) {
    expect(askedStyle[side]).toBe('rgb(135, 85, 0)');
  }

  const other = items.filter({ hasText: 'Who signs off' });
  await expect(other).not.toHaveClass(/is-asked/);
  await expect(other.locator('.history-cue-head')).not.toContainText('@');
});

test('export preview names the sources the way the meeting detail does', async ({
  page,
}) => {
  await openSaved(page);
  await expect(page.locator('.history-meta')).toContainText(
    'Microphone and system audio',
  );
  await page.getByRole('button', { name: 'Export Markdown…' }).click();
  const dialog = page.getByRole('dialog', { name: 'Review your export' });
  await expect(dialog.locator('pre')).toContainText(
    'Microphone and system audio',
  );
  await expect(dialog.locator('pre')).not.toContainText(
    'Microphone and application',
  );
});

test('on a narrow window the export actions stack full width without overflow', async ({
  page,
}) => {
  await page.setViewportSize({ width: 390, height: 844 });
  await openSaved(page);
  await page.getByRole('button', { name: 'Export Markdown…' }).click();
  const dialog = page.getByRole('dialog', { name: 'Review your export' });
  const actions = dialog.locator('.dialog-actions');
  const buttons = [
    actions.getByRole('button', { name: 'Cancel' }),
    actions.getByRole('button', { name: 'Copy Markdown' }),
    actions.getByRole('button', { name: 'Choose destination' }),
  ];
  const row = await actions.boundingBox();
  let previousBottom = -Infinity;
  for (const button of buttons) {
    const box = await button.boundingBox();
    expect(box).not.toBeNull();
    // Each action fills the row, one under the other in reading order.
    expect(Math.abs(box!.width - row!.width)).toBeLessThanOrEqual(1);
    expect(box!.y).toBeGreaterThanOrEqual(previousBottom);
    previousBottom = box!.y + box!.height;
  }
  expect(
    await page.evaluate(
      () =>
        document.documentElement.scrollWidth <=
        document.documentElement.clientWidth,
    ),
  ).toBe(true);
});
