import AxeBuilder from '@axe-core/playwright';
import { expect, test, type Page } from '@playwright/test';
import { standIn } from './fixtures/stand-in';
import type {} from './fixtures/native-microphone';
import type {} from './fixtures/native-meeting-qa';
import type {} from './fixtures/native-meeting-notes';
import type {} from './fixtures/native-meeting-history';

async function openNative(page: Page) {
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
  await page.goto('/');
}

async function openLiveAsk(page: Page) {
  await openNative(page);
  await page.evaluate(() =>
    window.liveTest.publish({
      live: true,
      status: 'running',
      transcript: [
        {
          id: 'qa-0',
          atMs: 12_000,
          speaker: 'You',
          text: 'Can we commit to Friday for the fictional greenhouse shipment?',
        },
        {
          id: 'qa-1',
          atMs: 38_000,
          speaker: 'Speaker 1',
          text: 'We chose a Saturday greenhouse check because legal review takes two days.',
        },
      ],
      cue: null,
      meetingNotes: 'none',
    }),
  );
  await page.getByRole('tab', { name: 'Ask', exact: true }).click();
}

test('Ask distinguishes danger alerts from quiet notices, restores focus, and offers Try again on scope errors', async ({
  page,
}) => {
  await openLiveAsk(page);
  const input = page.getByRole('textbox', { name: 'Your question' });
  const send = page.getByRole('button', { name: 'Send', exact: true });

  // Character counter stays quiet until the person types.
  await expect(page.locator('.ask-char-count')).toHaveCount(0);
  await input.fill('What day did we pick?');
  await expect(page.locator('.ask-char-count')).toHaveText('21/1,000');

  // Send failure renders a focused danger alert while keeping the question intact.
  await page.evaluate(() =>
    window.qaTest.fail('The provider is offline. Retry when connected.'),
  );
  await send.click();
  const alert = page.locator('.meeting-ask [role="alert"]');
  await expect(alert).toBeVisible();
  await expect(alert).toContainText('The provider is offline.');
  await expect(alert).toBeFocused();
  await expect(input).toHaveValue('What day did we pick?');

  // Sending succeeds; structured scope disclosure keeps all boundary disclosures readable.
  await send.click();
  await expect(page.locator('.ask-entry')).toHaveCount(1);
  await expect(page.locator('.ask-status')).toHaveCount(0);
  await page.getByText('Transcript scope and cost', { exact: true }).click();
  await expect(page.locator('.ask-scope-meta')).toContainText(
    'Transcript range',
  );
  await expect(page.locator('.ask-scope-meta')).toContainText('Estimated max');
  await expect(page.locator('.ask-scope-meta')).toContainText('Allowance');

  // Clear conversation returns focus to the question input with a quiet status notice.
  await page.getByRole('button', { name: 'Clear conversation' }).click();
  await expect(input).toBeFocused();
  await expect(page.locator('.ask-notice')).toContainText(
    'Conversation cleared. Ask budget allowances are unchanged.',
  );

  // Cancel answer returns focus cleanly to the question input.
  await page.evaluate(() => window.qaTest.hold());
  await input.fill('Check timing again');
  await send.click();
  await page.getByRole('button', { name: 'Cancel answer' }).click();
  await expect(input).toBeFocused();
  await expect(page.locator('.ask-notice')).toContainText('Stopped waiting.');

  // Scope failure shows an actionable Try again recovery control.
  await page.evaluate(() =>
    window.qaTest.scopeError('Temporary fictional scope timeout.'),
  );
  await page.getByRole('button', { name: 'Use latest transcript' }).click();
  await expect(alert).toContainText('Temporary fictional scope timeout.');
  const tryAgain = alert.getByRole('button', {
    name: 'Try again',
    exact: true,
  });
  await expect(tryAgain).toBeVisible();
  await page.evaluate(() => window.qaTest.scopeError(''));
  await tryAgain.click();
  await expect(alert).toHaveCount(0);
  await expect(page.locator('#ask-scope')).toBeVisible();
});

test('Saved-meeting Ask omits Use latest transcript when scope is ready and reveals transcript on demand', async ({
  page,
}) => {
  await standIn(page);
  await page.evaluate(() => {
    window.historyTest.add({
      title: 'Northwind Q4 launch readiness',
      startedAtMs: Date.UTC(2026, 10, 28, 15, 0),
      durationMs: 28 * 60_000,
      sources: 'both',
      application: 'Fictional Call',
      transcribedBy: 'Deepgram',
      notes: 'Confirm legal review SLA before Friday announcement.',
      cues: [],
      transcript: [
        {
          atMs: 12_000,
          label: 'you',
          text: 'Can we commit to Friday for the launch note?',
        },
        {
          atMs: 24_000,
          label: 'them',
          speakerId: 0,
          text: 'Earlier legal said review takes two days.',
        },
      ],
    });
  });
  await page.getByRole('button', { name: 'Meetings', exact: true }).click();
  await page
    .getByRole('button', { name: /^Northwind Q4 launch readiness/ })
    .click();

  const ask = page.getByRole('region', {
    name: 'Ask about this meeting',
    exact: true,
  });
  await expect(ask.locator('#ask-scope')).toBeVisible();
  await expect(
    ask.getByRole('button', { name: 'Use latest transcript' }),
  ).toHaveCount(0);
  // The way to the transcript is at the top of the page, not here as well.
  await expect(
    ask.getByRole('button', { name: 'View transcript', exact: true }),
  ).toHaveCount(0);
  await expect(
    page.getByRole('button', { name: 'View transcript', exact: true }),
  ).toBeVisible();
});

test('Meeting Notes retry review supports Escape, structured metadata, and kept Copy notes', async ({
  page,
}) => {
  await openNative(page);
  await page.evaluate(() => {
    Object.defineProperty(navigator, 'clipboard', {
      configurable: true,
      value: {
        writeText: async (text: string) => {
          (window as unknown as { __copiedNotes?: string }).__copiedNotes =
            text;
        },
      },
    });
    window.liveTest.publish({
      live: true,
      status: 'ended',
      transcript: [
        {
          id: 't1-0-0',
          atMs: 5_000,
          speaker: 'Speaker',
          text: 'The fictional greenhouse keys are in the blue tin.',
        },
      ],
      cue: null,
      meetingNotes: 'none',
    });
    window.meetingNotesTest.failNext(
      'None of the notes that came back passed the checks (the items cited no line, or more than eight), so none are shown. No notes were written. Nothing will be sent automatically.',
    );
  });

  const notesRegion = page.getByRole('region', {
    name: 'Meeting notes',
    exact: true,
  });
  await notesRegion.getByRole('button', { name: 'Generate notes' }).click();
  const reviewBtn = notesRegion.getByRole('button', {
    name: 'Review one retry',
    exact: true,
  });
  await reviewBtn.click();

  // Structured review metadata renders cleanly and Escape cancels back to Review one retry.
  await expect(notesRegion.locator('.meeting-notes-review-meta')).toContainText(
    'Destination',
  );
  await expect(notesRegion.locator('.meeting-notes-review-meta')).toContainText(
    'Combined cap',
  );
  await page.keyboard.press('Escape');
  await expect(notesRegion.locator('.meeting-notes-retry')).toHaveCount(0);
  await expect(reviewBtn).toBeFocused();

  // Confirming retry produces editable draft, and keeping offers Copy notes.
  await reviewBtn.click();
  await notesRegion
    .getByRole('button', { name: 'Send final retry', exact: true })
    .click();
  await expect(
    notesRegion.getByRole('textbox', { name: 'Notes to keep, editable' }),
  ).toBeVisible();
  await notesRegion
    .getByRole('button', { name: 'Keep with this meeting', exact: true })
    .click();
  await notesRegion
    .getByRole('button', { name: 'Copy notes', exact: true })
    .click();
  await expect(notesRegion).toContainText('Notes copied to clipboard.');
  expect(
    await page.evaluate(
      () => (window as unknown as { __copiedNotes?: string }).__copiedNotes,
    ),
  ).toContain('greenhouse keys');
});

for (const viewport of [
  { name: 'desktop', width: 1280, height: 900 },
  { name: 'narrow', width: 390, height: 844 },
]) {
  test(`Ask and Meeting Notes clarity states pass axe-core with zero horizontal overflow at ${viewport.width}px`, async ({
    page,
  }) => {
    await page.setViewportSize({
      width: viewport.width,
      height: viewport.height,
    });
    await openLiveAsk(page);

    // Ask answer + expanded scope + error alert
    await page
      .getByRole('textbox', { name: 'Your question' })
      .fill('What day did we pick?');
    await page.getByRole('button', { name: 'Send', exact: true }).click();
    await expect(page.locator('.ask-entry')).toHaveCount(1);
    await page.getByText('Transcript scope and cost', { exact: true }).click();
    await page.evaluate(() =>
      window.qaTest.fail('The provider is offline. Retry when connected.'),
    );
    await page
      .getByRole('textbox', { name: 'Your question' })
      .fill('Follow up?');
    await page.getByRole('button', { name: 'Send', exact: true }).click();
    await expect(page.locator('.meeting-ask [role="alert"]')).toBeVisible();

    expect(
      await page.evaluate(
        () => document.documentElement.scrollWidth - window.innerWidth,
      ),
    ).toBeLessThanOrEqual(0);
    expect(
      (await new AxeBuilder({ page }).include('.meeting-ask').analyze())
        .violations,
    ).toEqual([]);

    // Post-call Meeting Notes retry review
    await page.getByRole('tab', { name: 'Notes', exact: true }).click();
    await page.evaluate(() => {
      window.liveTest.publish({
        live: true,
        status: 'ended',
        meetingNotes: 'none',
      });
      window.meetingNotesTest.failNext(
        'None of the notes that came back passed the checks (the items cited no line, or more than eight), so none are shown. No notes were written. Nothing will be sent automatically.',
      );
    });
    const notesRegion = page.getByRole('region', {
      name: 'Meeting notes',
      exact: true,
    });
    await notesRegion.getByRole('button', { name: 'Generate notes' }).click();
    await notesRegion
      .getByRole('button', { name: 'Review one retry', exact: true })
      .click();

    expect(
      await page.evaluate(
        () => document.documentElement.scrollWidth - window.innerWidth,
      ),
    ).toBeLessThanOrEqual(0);
    expect(
      (await new AxeBuilder({ page }).include('.meeting-notes').analyze())
        .violations,
    ).toEqual([]);
  });
}
