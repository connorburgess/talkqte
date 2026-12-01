// User-facing clarity, calendar privacy disclosure, dock prompt wrapping, and
// keyboard/narrow ergonomics regressions for CalendarAgenda, CalendarPrompt,
// CallEndPrompt, and KeepMeetingChoice. Fictional stand-in fixtures only.
import { expect, test, type Page } from '@playwright/test';
import { standIn, startLive } from './fixtures/stand-in';

test.use({ timezoneId: 'UTC', locale: 'en-GB' });

async function openCompanion(page: Page, height = 232) {
  await page.emulateMedia({ reducedMotion: 'reduce' });
  await page.setViewportSize({ width: 320, height });
  await standIn(page, '/?window=cue');
}

test('CalendarAgenda exposes a collapsible keyboard-accessible Calendar privacy disclosure and clean narrow recovery layout', async ({
  page,
}) => {
  await page.setViewportSize({ width: 390, height: 844 });
  await standIn(page, '/?live&keys=set');

  await page.getByRole('button', { name: 'Use Apple Calendar' }).click();
  const agenda = page.getByRole('region', { name: 'Calendar agenda' });
  await expect(agenda).toBeVisible();

  // Privacy disclosure starts collapsed and opens via keyboard without leaking titles.
  const privacyToggle = agenda.getByRole('button', {
    name: 'Calendar privacy',
    exact: true,
  });
  await expect(privacyToggle).toHaveAttribute('aria-expanded', 'false');
  await expect(agenda.locator('.calendar-privacy-body')).toBeHidden();
  const toggleBox = (await privacyToggle.boundingBox())!;
  expect(toggleBox.height).toBeGreaterThanOrEqual(44);

  await privacyToggle.press('Enter');
  await expect(privacyToggle).toHaveAttribute('aria-expanded', 'true');
  await expect(agenda.locator('.calendar-privacy-body')).toBeVisible();
  await expect(agenda.locator('.calendar-privacy-body')).toContainText(
    'not sent to transcription or cue providers',
  );
  await privacyToggle.press('Enter');
  await expect(privacyToggle).toHaveAttribute('aria-expanded', 'false');

  // Error alert Retry button stays full-width and >= 44px tall at 390px with zero overflow.
  await page.evaluate(() =>
    window.calendarTest.emitAgenda({
      stale: true,
      error: 'Could not refresh Apple Calendar right now.',
    }),
  );
  const retry = agenda.getByRole('button', { name: 'Retry', exact: true });
  await expect(retry).toBeVisible();
  const retryBox = (await retry.boundingBox())!;
  expect(retryBox.height).toBeGreaterThanOrEqual(44);
  expect(retryBox.width).toBeGreaterThanOrEqual(250);

  const overflow = await page.evaluate(
    () => document.documentElement.scrollWidth > window.innerWidth,
  );
  expect(overflow).toBe(false);
});

test('CalendarPrompt wraps long titles so start timing stays visible in standard and large dock sizes', async ({
  page,
}) => {
  for (const [size, height] of [
    ['standard', 232],
    ['large', 276],
  ] as const) {
    await openCompanion(page, height);
    await page.evaluate(async (qSize) => {
      await window.liveTest.setQuestionSize(qSize);
      await window.liveTest.publish({
        calendarPrompt: {
          id: 21,
          title: 'Weekly Design Sync & Architecture Review',
          minutesUntilStart: 2,
        },
      });
    }, size);

    const card = page.getByRole('region', {
      name: 'Weekly Design Sync & Architecture Review starts in 2 min',
    });
    await expect(card).toBeVisible();
    await expect(card).toContainText(
      'Prepares the notebook title locally; nothing is captured or sent.',
    );

    const title = card.locator('.calendar-prompt-title');
    const style = await title.evaluate((el) => {
      const s = getComputedStyle(el);
      return {
        whiteSpace: s.whiteSpace,
        scrollHeight: el.scrollHeight,
        clientHeight: el.clientHeight,
      };
    });
    expect(style.whiteSpace).toBe('normal');
    expect(style.scrollHeight).toBeLessThanOrEqual(style.clientHeight + 2);

    const bounds = await page.evaluate(() => ({
      width: document.documentElement.scrollWidth,
      height: document.querySelector('main')!.scrollHeight,
      innerWidth,
      innerHeight,
    }));
    expect(bounds.width).toBeLessThanOrEqual(bounds.innerWidth);
    expect(bounds.height).toBeLessThanOrEqual(bounds.innerHeight);
  }
});

test('CallEndPrompt announces its title via status role and KeepMeetingChoice keeps 44px narrow label target', async ({
  page,
}) => {
  // CallEndPrompt announces status consistently with CallPrompt / CalendarPrompt / EndPrompt.
  await page.emulateMedia({ reducedMotion: 'reduce' });
  await page.setViewportSize({ width: 320, height: 232 });
  await standIn(page, '/?window=cue&live');
  await startLive(page);
  await page.evaluate(() =>
    window.liveTest.publish({ callEndPrompt: { id: 31 } }),
  );
  const endCard = page.getByRole('region', { name: 'Call ended' });
  await expect(endCard.getByRole('status')).toHaveText('Call ended');

  // KeepMeetingChoice has >= 44px narrow label target inside export review dialog.
  await page.setViewportSize({ width: 390, height: 844 });
  await standIn(page, '/');
  await page.evaluate(() =>
    window.liveTest.publish({
      live: true,
      status: 'ended',
      transcript: [
        {
          id: 't1-0-0',
          atMs: 5_000,
          speaker: 'Speaker',
          text: 'Fictional summary line.',
        },
      ],
      notes: 'Fictional wrap-up note.',
      cue: null,
    }),
  );
  await page
    .getByRole('button', { name: 'Export Markdown…', exact: true })
    .click();
  const dialog = page.getByRole('dialog', { name: 'Review your export' });
  const label = dialog.locator('.keep-meeting label');
  await expect(label).toBeVisible();
  const labelBox = (await label.boundingBox())!;
  expect(labelBox.height).toBeGreaterThanOrEqual(44);
});
