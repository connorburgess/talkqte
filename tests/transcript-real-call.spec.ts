import { expect, test, type Page } from '@playwright/test';
import type {} from './fixtures/native-microphone';

// A call heard on laptop speakers, after the fixes: the engine delivers a
// remote speaker's turns as whole lines, the microphone's copies of them are
// held as likely echoes, and the listener's own line stays theirs. Fictional
// lines only.

const systemAudio = {
  microphone: true,
  application: 'System audio',
  applicationAttached: true,
};

async function openLive(page: Page) {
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
  await page.evaluate(() => window.liveTest.start());
}

test('one remote speaker is one turn with a time range, their copies on the microphone are not shown as yours', async ({
  page,
}) => {
  await openLive(page);
  await page.evaluate(
    (sources) =>
      window.liveTest.publish({
        sources: {
          ...sources,
          echoDropped: 3,
          echoes: [
            {
              id: 'c1-0-1',
              atMs: 10_120,
              speaker: 'You',
              text: 'the fictional depot review is first',
            },
            {
              id: 'c1-0-2',
              atMs: 15_320,
              speaker: 'You',
              text: 'we moved the stock count to the second Thursday',
            },
            {
              id: 'c1-0-3',
              atMs: 21_120,
              speaker: 'You',
              text: 'the night shift starts on aisle four',
            },
          ],
        },
        transcript: [
          {
            id: 'c1-1-1',
            atMs: 10_000,
            speaker: 'Speaker 1',
            speakerId: 0,
            text: 'Thanks for joining, the fictional depot review is first on the list today.',
          },
          {
            id: 'c1-1-2',
            atMs: 15_200,
            speaker: 'Speaker 1',
            speakerId: 0,
            text: 'We moved the stock count to the second Thursday of the month.',
          },
          {
            id: 'c1-1-3',
            atMs: 20_000,
            speaker: 'Speaker 1',
            speakerId: 0,
            text: 'The scanners came late again, so the night shift starts on aisle four.',
          },
          {
            id: 'c1-0-4',
            atMs: 26_600,
            speaker: 'You',
            text: 'Can the regional office take the totals on Monday?',
          },
          {
            id: 'c1-1-4',
            atMs: 31_000,
            speaker: 'Speaker 2',
            speakerId: 1,
            text: 'Monday works if the cold room count is finished by Friday.',
          },
        ],
      }),
    systemAudio,
  );
  await page.getByRole('tab', { name: /Transcript/ }).click();
  const transcript = page.locator('#transcript-panel');
  const turns = transcript.locator('.transcript-segment');
  // Speaker 1's three lines are one turn; no "You" row between them.
  await expect(turns).toHaveCount(3);
  await expect(
    turns.nth(0).locator('.transcript-segment-head time'),
  ).toHaveText('0:10–0:20');
  await expect(turns.nth(0).locator('.transcript-line')).toHaveCount(3);
  await expect(turns.nth(0)).not.toContainText('You');
  await expect(turns.nth(1)).toContainText('You');
  await expect(turns.nth(1)).toContainText(
    'Can the regional office take the totals on Monday?',
  );
  await expect(turns.nth(2)).toContainText('Speaker 2');
  // The copies are counted, hidden, and said plainly.
  await expect(
    transcript.getByRole('button', { name: 'Show 3 likely echo lines' }),
  ).toHaveAttribute('aria-expanded', 'false');
  await expect(
    transcript.getByText('the night shift starts on aisle four', {
      exact: true,
    }),
  ).toHaveCount(0);
  await expect(
    page.getByRole('status').filter({ hasText: 'picking up the call' }).first(),
  ).toBeAttached();
});
