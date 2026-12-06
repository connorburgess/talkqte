// Fictional transcripts only. Scripted answers check the panel copy, not model quality.
import { expect, test, type Page } from '@playwright/test';
import type {} from './fixtures/native-microphone';
import type {} from './fixtures/native-meeting-qa';
async function open(page: Page, count = 2) {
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
  await page.evaluate(
    (count) =>
      window.liveTest.publish({
        live: true,
        status: 'running',
        transcript: Array.from({ length: count }, (_, i) => ({
          id: `qa-${i}`,
          atMs: i * 1000,
          speaker: 'Speaker',
          text:
            i === 1
              ? 'We chose a Saturday greenhouse check.'
              : `Fictional greenhouse discussion ${i}.`,
        })),
      }),
    count,
  );
  await page.getByRole('tab', { name: 'Ask', exact: true }).click();
}
const input = (page: Page) =>
  page.getByRole('textbox', { name: 'Your question' });
const send = (page: Page) =>
  page.getByRole('button', { name: 'Send', exact: true });
async function savedMeeting(page: Page) {
  await open(page);
  const id = await page.evaluate(() =>
    window.historyTest.add({
      title: 'Fictional greenhouse review',
      startedAtMs: Date.UTC(2026, 0, 3),
      durationMs: 236000,
      sources: 'both',
      notes: 'Excluded private-for-fixture notes',
      cues: [],
      transcript: Array.from({ length: 236 }, (_, i) => ({
        atMs: i * 1000,
        label: i === 0 || i === 3 ? ('you' as const) : ('them' as const),
        echo: i === 0 || i === 3,
        text:
          i <= 1
            ? 'Put the greenhouse thermometer on the shaded shelf.'
            : i <= 3
              ? 'Friday?'
              : `Fictional greenhouse observation ${i}.`,
      })),
    }),
  );
  await page.getByRole('button', { name: 'Meetings', exact: true }).click();
  await page
    .locator('.history-item')
    .filter({ hasText: 'Fictional greenhouse review' })
    .click();
  await expect(
    page.getByRole('heading', { name: 'Ask about this meeting' }),
  ).toBeVisible();
  return id;
}
test('a summary answer shows what the checker removed; an unchecked answer says why and offers meeting notes', async ({
  page,
}) => {
  await savedMeeting(page);
  await page.evaluate(() =>
    window.qaTest.answer({
      answer:
        'The group reviewed greenhouse observations and placed the thermometer on the shaded shelf.',
      insufficient: false,
      citations: ['saved-line-1', 'saved-line-4'],
      checks: ['2 cited lines were not in this transcript and were removed.'],
    }),
  );
  await input(page).fill('what happened in this meet');
  await send(page).click();
  const entry = page.locator('.ask-entry');
  await expect(entry).toContainText(
    '2 cited lines were not in this transcript and were removed.',
  );
  await expect(
    entry.getByRole('group', { name: 'Answer sources' }).getByRole('button'),
  ).toHaveCount(2);
  const unchecked =
    'The answer could not be checked against the transcript: it did not point to any line of this transcript, so it is not shown.';
  await page.evaluate((message) => window.qaTest.fail(message), unchecked);
  await input(page).fill('what happened in this meet');
  await send(page).click();
  const alert = page.getByRole('alert');
  await expect(alert).toContainText(unchecked);
  await expect(alert).not.toContainText('Try another question');
  await expect(alert).toContainText(
    'For a summary of the whole meeting, write meeting notes.',
  );
  await alert.getByRole('button', { name: 'Write meeting notes' }).click();
  await expect(
    page.getByRole('heading', { name: 'Regenerate meeting notes' }),
  ).toBeFocused();
  expect(
    await page.evaluate(
      () =>
        window.qaTest.calls.filter((c) => c.command === 'ask_question').length,
    ),
  ).toBe(2);
});
test('during a running session an unchecked answer explains itself without a notes action', async ({
  page,
}) => {
  await open(page);
  await page.evaluate(() =>
    window.qaTest.fail(
      "The answer could not be checked against the transcript: the model's reply was not in the expected answer format.",
    ),
  );
  await input(page).fill('what happened in this meet');
  await send(page).click();
  const alert = page.getByRole('alert');
  await expect(alert).toContainText('Ask again, or ask about one part');
  await expect(
    alert.getByRole('button', { name: 'Write meeting notes' }),
  ).toHaveCount(0);
  await expect(input(page)).toHaveValue('what happened in this meet');
});
