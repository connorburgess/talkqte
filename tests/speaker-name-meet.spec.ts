import { expect, test, type Page } from '@playwright/test';
import type {} from './fixtures/native-microphone';
import type {} from './fixtures/native-speaker-names';

// Authored native replies: these test the rendered offer, not the Rust
// matcher. Names and lines are fictional.
const lines = [
  {
    id: 'ada-1',
    speaker: 'Speaker 1',
    speakerId: 0,
    atMs: 10_000,
    text: 'A fictional update about the garden rota.',
  },
  {
    id: 'ada-2',
    speaker: 'Speaker 1',
    speakerId: 0,
    atMs: 13_000,
    text: 'Saturdays are still uncovered.',
  },
  {
    id: 'room-1',
    speaker: 'Speaker 2',
    speakerId: 1,
    atMs: 16_000,
    text: 'We can take one Saturday a month.',
  },
];
const fromMeet = {
  id: '1',
  speakerId: 0,
  name: 'Ada Park',
  conflicted: false,
  evidence: 'callApp',
  sources: [
    { id: 'ada-1', atMs: 10_000, text: lines[0].text },
    { id: 'ada-2', atMs: 13_000, text: lines[1].text },
  ],
};

async function open(page: Page, proposals: unknown[]) {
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
  await page.evaluate(
    async ({ transcript, proposals }) => {
      await window.liveTest.start();
      await window.liveTest.publish({
        sources: {
          microphone: true,
          application: 'Fictional Call',
          applicationAttached: true,
        },
        transcript,
      });
      await window.speakerNamesTest.set(proposals as never);
    },
    { transcript: lines, proposals },
  );
  await page.getByRole('tab', { name: /Transcript/ }).click();
}

test('a Google Meet offer names its evidence and still needs confirmation', async ({
  page,
}) => {
  await open(page, [fromMeet]);
  const offer = page.getByRole('complementary', {
    name: 'Name suggestion for Speaker 1',
  });
  await expect(offer).toContainText('Use Ada Park for Speaker 1?');
  await expect(offer).toContainText(
    'Google Meet showed this person speaking during these lines',
  );
  await expect(offer).not.toContainText('Suggested from the transcript');
  await expect(
    offer.getByRole('button', { name: /^Read line at / }),
  ).toHaveCount(2);
  await expect(
    page.getByRole('button', { name: 'Rename Speaker 1', exact: true }),
  ).toBeVisible();
  await offer
    .getByRole('button', { name: /^Read line at / })
    .first()
    .click();
  await expect(page.locator('#transcript-line-ada-1')).toBeFocused();
  await offer.getByRole('button', { name: 'Use name', exact: true }).click();
  await expect(
    page.getByRole('button', { name: 'Rename Ada Park', exact: true }),
  ).toBeVisible();
  expect(
    await page.evaluate(() => window.speakerNamesTest.decisions()),
  ).toEqual([
    {
      session: await page.evaluate(() => window.liveTest.session().session),
      candidateId: '1',
      accept: true,
    },
  ]);
});

test('one Meet name for several speakers offers no name, only manual naming', async ({
  page,
}) => {
  await open(page, [
    {
      ...fromMeet,
      name: 'Room 4B',
      sharedWith: [1],
      sources: [{ id: 'ada-1', atMs: 10_000, text: lines[0].text }],
    },
  ]);
  const offer = page.getByRole('complementary', {
    name: 'Name suggestion for Speaker 1',
  });
  await expect(offer).toContainText(
    'Google Meet showed one name, Room 4B, for Speakers 1 and 2. Name them yourself.',
  );
  await expect(
    offer.getByRole('button', { name: 'Use name', exact: true }),
  ).toHaveCount(0);
  await offer
    .getByRole('button', { name: 'Rename manually', exact: true })
    .click();
  await expect(
    page.getByRole('textbox', { name: 'Speaker 1 name' }),
  ).toBeFocused();
});

test('an introduction offer keeps its original wording', async ({ page }) => {
  await open(page, [
    {
      ...fromMeet,
      evidence: undefined,
      name: 'River',
      sources: [{ id: 'ada-1', atMs: 10_000, text: lines[0].text }],
    },
  ]);
  const offer = page.getByRole('complementary', {
    name: 'Name suggestion for Speaker 1',
  });
  await expect(offer).toContainText('Suggested from the transcript');
  await expect(
    offer.getByRole('button', { name: /^Read introduction at / }),
  ).toHaveCount(1);
});
