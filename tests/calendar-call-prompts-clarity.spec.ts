// User-facing clarity, dock prompt wrapping, and keyboard/narrow ergonomics
// regressions for CalendarAgenda, CalendarPrompt, CallEndPrompt, and
// KeepMeetingChoice. Fictional stand-in fixtures only.
import { expect, test, type Page } from '@playwright/test';
import { standIn, startLive } from './fixtures/stand-in';

test.use({ timezoneId: 'UTC', locale: 'en-GB' });

async function openCompanion(page: Page, height = 232) {
  await page.emulateMedia({ reducedMotion: 'reduce' });
  await page.setViewportSize({ width: 320, height });
  await standIn(page, '/?window=cue');
}

test('CalendarAgenda omits the static Calendar privacy accordion and keeps a clean narrow recovery layout', async ({
  page,
}) => {
  await page.setViewportSize({ width: 390, height: 844 });
  await standIn(page, '/?live&keys=set');

  await page.getByRole('button', { name: 'Use Apple Calendar' }).click();
  const agenda = page.getByRole('region', { name: 'Calendar agenda' });
  await expect(agenda).toBeVisible();

  await expect(
    agenda.getByRole('button', { name: 'Calendar privacy', exact: true }),
  ).toHaveCount(0);
  await expect(agenda.locator('.calendar-privacy-disclosure')).toHaveCount(0);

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

test('a calendar title too long for the dock is shortened, never the time it starts', async ({
  page,
}) => {
  const title =
    'Quarterly partner programme review with the regional distribution leads and the fictional finance steering group';
  for (const [size, height, minutes, when] of [
    ['standard', 232, 4, 'Starts in 4 min'],
    ['large', 276, -3, 'Started 3 min ago'],
  ] as const) {
    await openCompanion(page, height);
    await page.evaluate(
      async ([qSize, value, mins]) => {
        await window.liveTest.setQuestionSize(qSize);
        await window.liveTest.publish({
          calendarPrompt: { id: 22, title: value, minutesUntilStart: mins },
        });
      },
      [size, title, minutes] as const,
    );
    // Assistive technology still hears the whole sentence.
    const card = page.getByRole('region', {
      name: `${title} ${when.toLowerCase()}`,
    });
    await expect(card).toBeVisible();
    const timing = card.locator('.calendar-prompt-when');
    await expect(timing).toBeVisible();
    const fit = await card.evaluate((el) => {
      const box = el.getBoundingClientRect();
      const t = el.querySelector('.calendar-prompt-when')!;
      const r = t.getBoundingClientRect();
      const name = el.querySelector('.calendar-prompt-name')!;
      return {
        inside: r.top >= box.top && r.bottom <= box.bottom,
        oneLine: r.height < 30,
        nameClamped: name.scrollHeight > name.clientHeight + 2,
        text: getComputedStyle(t, '::first-letter').textTransform,
        scrollHeight: document.querySelector('main')!.scrollHeight,
      };
    });
    // The time is on its own visible line, capitalised there; the title gives way.
    expect(fit).toMatchObject({
      inside: true,
      oneLine: true,
      nameClamped: true,
      text: 'uppercase',
    });
    expect(fit.scrollHeight).toBeLessThanOrEqual(height);
  }
});

test('a long meeting application name wraps in the call offer and Turn off offers keeps its row', async ({
  page,
}) => {
  const app = 'Fictional Enterprise Conferencing Suite';
  for (const [size, height] of [
    ['standard', 232],
    ['large', 276],
  ] as const) {
    await openCompanion(page, height);
    await page.evaluate(
      async ([qSize, application]) => {
        await window.liveTest.setQuestionSize(qSize);
        await window.liveTest.publish({
          callPrompt: { id: 23, application, kind: 'meeting' },
        });
      },
      [size, app] as const,
    );
    await expect(page.getByRole('status')).toHaveText(`Call in ${app}`);
    const notFor = page.getByRole('button', { name: `Not for ${app}` });
    const off = page.getByRole('button', { name: 'Turn off offers' });
    await expect(notFor).toBeVisible();
    await expect(off).toBeVisible();
    const layout = await page.evaluate(() => {
      const title = document.querySelector(
        '.call-start-prompt .call-prompt-title',
      )!;
      const off = document.querySelector('.call-prompt-off')!;
      const notFor = document.querySelector('.call-prompt-not-for-app')!;
      return {
        titleWhole: title.scrollHeight <= title.clientHeight + 2,
        offWhole: off.scrollWidth <= off.clientWidth + 1,
        sameRow:
          Math.abs(
            off.getBoundingClientRect().top -
              notFor.getBoundingClientRect().top,
          ) < 2,
        height: document.querySelector('main')!.scrollHeight,
        width: document.documentElement.scrollWidth,
      };
    });
    expect(layout).toMatchObject({
      titleWhole: true,
      offWhole: true,
      sameRow: true,
    });
    expect(layout.height).toBeLessThanOrEqual(height);
    expect(layout.width).toBeLessThanOrEqual(320);
    // The offer never takes focus from the meeting.
    expect(await page.evaluate(() => document.activeElement?.tagName)).toBe(
      'BODY',
    );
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
