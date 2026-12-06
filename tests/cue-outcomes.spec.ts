import AxeBuilder from '@axe-core/playwright';
import { expect, test, type Page } from '@playwright/test';
import { standIn } from './fixtures/stand-in';
import type { CueOutcomes } from '../src/lib/processing';

const empty: CueOutcomes = {
  registered: true,
  dispatched: 0,
  pending: 0,
  quiet: 0,
  shown: 0,
  resolved: 0,
  withdrawn: 0,
  suppressed: 0,
  stale: 0,
  cancelled: 0,
  errors: 0,
  blocked: 0,
  lastIssue: null,
};
const states = [
  {
    name: 'unregistered',
    value: { ...empty, registered: false },
    message: 'No model cue processor was registered',
  },
  { name: 'no-dispatch', value: empty, message: 'No cue requests were queued' },
  {
    name: 'quiet',
    value: { ...empty, dispatched: 3, quiet: 3 },
    message: 'The model chose quiet for every evaluated request',
  },
  {
    name: 'failed',
    value: {
      ...empty,
      dispatched: 2,
      quiet: 1,
      errors: 1,
      lastIssue: 'invalidReply' as const,
    },
    message: 'Some cue requests failed',
  },
  {
    name: 'gated',
    value: { ...empty, dispatched: 3, suppressed: 1, stale: 1, cancelled: 1 },
    message: 'Requests were gated or retired',
  },
  {
    name: 'pending',
    value: { ...empty, dispatched: 1, pending: 1 },
    message: 'A cue request is still awaiting an outcome',
  },
  {
    name: 'shown',
    value: { ...empty, dispatched: 2, shown: 1, quiet: 1 },
    message: 'The engine accepted model cues for display',
  },
  {
    name: 'blocked',
    value: { ...empty, blocked: 1, lastIssue: 'requestLimit' as const },
    message: 'Processing was blocked before a cue request',
  },
];

async function openDiagnostics(page: Page) {
  await page.getByRole('button', { name: 'Settings', exact: true }).click();
  await page
    .getByRole('navigation', { name: 'Settings sections' })
    .getByRole('link', { name: 'Privacy & setup', exact: true })
    .click();
  const diagnostics = page.getByRole('region', {
    name: 'Diagnostics',
    exact: true,
  });
  await diagnostics.getByRole('button', { name: 'Show diagnostics' }).click();
  return diagnostics;
}

for (const state of states) {
  test(`session outcome ${state.name} is readable, content-free and scoped at narrow width`, async ({
    page,
  }) => {
    await page.setViewportSize({ width: 390, height: 844 });
    await standIn(page, '/?live');
    await page.evaluate(async (value) => {
      await window.liveTest.start();
      const session = window.liveTest.session();
      await window.captureTest.send({
        session: session.session,
        outcomes: value,
      });
    }, state.value);
    const diagnostics = await openDiagnostics(page);
    const outcomes = diagnostics.getByRole('region', {
      name: 'Session cue outcomes',
    });
    await expect(outcomes).toContainText(state.message);
    await expect(diagnostics.getByLabel('Diagnostics report')).toBeFocused();
    await outcomes.getByText('Review outcome counts', { exact: true }).click();
    await expect(
      outcomes
        .locator('dt', { hasText: /^Queued for evaluation$/ })
        .locator('..')
        .locator('dd'),
    ).toHaveText(String(state.value.dispatched));
    await expect(outcomes).toContainText(
      'not a bill or proof of a provider call',
    );
    if (state.name === 'failed' || state.name === 'blocked')
      await expect(outcomes).toContainText(
        'This view does not retry requests.',
      );
    if (state.name === 'failed')
      await expect(outcomes).toContainText(
        'The reply did not pass validation.',
      );
    expect(
      await page.evaluate(
        () => document.documentElement.scrollWidth > window.innerWidth,
      ),
    ).toBe(false);
    const audit = await new AxeBuilder({ page })
      .include('.session-cue-outcomes')
      .withTags(['wcag2a', 'wcag2aa', 'wcag21aa', 'wcag22aa'])
      .analyze();
    expect(audit.violations).toEqual([]);
  });
}

test('refresh refuses a different session and malformed counts rather than inferring quiet', async ({
  page,
}) => {
  await standIn(page, '/?live');
  await page.evaluate(
    async (value) => {
      await window.liveTest.start();
      await window.captureTest.send({
        session: 'old-session',
        outcomes: value,
      });
    },
    { ...empty, dispatched: 1, quiet: 1 },
  );
  const diagnostics = await openDiagnostics(page);
  const outcomes = diagnostics.getByRole('region', {
    name: 'Session cue outcomes',
  });
  await expect(outcomes).toContainText('Outcome details are unavailable');
  await expect(diagnostics.getByLabel('Diagnostics report')).not.toContainText(
    'Chose quiet: 1',
  );
  for (const value of [
    { ...empty, dispatched: -1 },
    { ...empty, quiet: 1 },
    { ...empty, pending: 2, dispatched: 2 },
    { ...empty, dispatched: Number.MAX_SAFE_INTEGER + 1 },
    { ...empty, lastIssue: 'FICTIONAL_PRIVATE_ERROR_SENTINEL' },
  ]) {
    await page.evaluate(async (value) => {
      await window.captureTest.send({
        session: window.liveTest.session().session,
        outcomes: value as CueOutcomes,
      });
    }, value);
    await diagnostics
      .getByRole('button', { name: 'Refresh', exact: true })
      .click();
    await expect(outcomes).toContainText('Outcome details are unavailable');
    await expect(
      diagnostics.getByLabel('Diagnostics report'),
    ).not.toContainText('SENTINEL');
    await expect(
      outcomes.getByText('Review outcome counts', { exact: true }),
    ).toHaveCount(0);
  }
});

test('saved meeting outcomes remain bound to the selected record and older history remains unknown', async ({
  page,
}) => {
  await standIn(page);
  await page.evaluate(
    (value) => {
      for (const [title, outcomes] of [
        ['Garden review', value],
        ['Legacy review', undefined],
      ] as const) {
        window.historyTest.add({
          title,
          startedAtMs: Date.UTC(2026, 10, 28),
          durationMs: 60_000,
          sources: 'microphone',
          transcript: [
            { atMs: 1000, text: 'A fictional review needs a named owner.' },
          ],
          notes: '',
          cues: [],
          cueOutcomes: outcomes,
          microphone: outcomes
            ? { backend: 'cpal', fallbackStage: 'initialize' }
            : undefined,
        });
      }
    },
    {
      ...empty,
      dispatched: 2,
      quiet: 1,
      errors: 1,
      lastIssue: 'unreachable' as const,
    },
  );
  await page.getByRole('button', { name: 'Meetings', exact: true }).click();
  await page.getByRole('button', { name: /^Garden review/ }).click();
  await page.getByText('Meeting diagnostics', { exact: true }).click();
  const outcomes = page.getByRole('region', { name: 'Session cue outcomes' });
  await expect(outcomes).toContainText('Some cue requests failed');
  await expect(outcomes).toContainText(
    'Outcome details apply only to this saved meeting',
  );
  await expect(outcomes).toContainText('The provider could not be reached');
  // Which microphone backend ran is kept with the meeting, beside its cue
  // outcomes, so an echo can be traced to voice processing.
  await expect(
    page.getByText(
      'Microphone: voice processing failed at initialize, fell back to CPAL',
      { exact: true },
    ),
  ).toBeVisible();
  await page
    .getByRole('button', { name: 'Back to meetings', exact: true })
    .click();
  await page.getByRole('button', { name: /^Legacy review/ }).click();
  await page.getByText('Meeting diagnostics', { exact: true }).click();
  await expect(outcomes).toContainText('Outcome details are unavailable');
  await expect(page.getByText(/^Microphone:/)).toHaveCount(0);
  await expect(outcomes).not.toContainText('Some cue requests failed');
});

test('keyboard review works at 320px and a 200-percent equivalent content width', async ({
  page,
}) => {
  await page.setViewportSize({ width: 320, height: 844 });
  await standIn(page, '/?live');
  await page.evaluate(
    async (value) => {
      await window.liveTest.start();
      await window.captureTest.send({
        session: window.liveTest.session().session,
        outcomes: value,
      });
    },
    { ...empty, dispatched: 1, quiet: 1 },
  );
  const diagnostics = await openDiagnostics(page);
  const summary = diagnostics.getByText('Review outcome counts', {
    exact: true,
  });
  await expect(diagnostics.getByLabel('Diagnostics report')).toBeFocused();
  await page.keyboard.press('Shift+Tab');
  await expect(summary).toBeFocused();
  await page.keyboard.press('Enter');
  await expect(
    diagnostics.locator('.session-cue-outcome-details dl'),
  ).toBeVisible();
  expect(
    await page.evaluate(
      () => document.documentElement.scrollWidth > innerWidth,
    ),
  ).toBe(false);
});
