// A saved meeting's page as a whole: long words wrap, turn times can be
// tapped, a meeting without notes is not told that it has some, and the
// keyboard follows a press. Every meeting here is made up.
import { expect, test, type Page } from '@playwright/test';
import { standIn } from './fixtures/stand-in';
import type {} from './fixtures/native-meeting-history';

const title = 'Fictional tool library';
const meeting = {
  title,
  startedAtMs: Date.UTC(2026, 4, 15, 14),
  durationMs: 900_000,
  sources: 'both',
  notes: 'Bring gloves.',
  meetingNotes: '## Decisions\n\n- Open on Saturdays.',
  speakerNames: { 0: 'Priya' },
  transcript: [
    { atMs: 1_000, endMs: 4_000, label: 'you', text: 'Who has the key?' },
    {
      atMs: 9_000,
      endMs: 12_000,
      label: 'them',
      speakerId: 0,
      text: 'I do, until Friday.',
    },
  ],
  cues: [],
};

async function open(
  page: Page,
  change: object = {},
  { audio = false, aiApps = false } = {},
) {
  const saved = { ...meeting, ...change };
  await page.addInitScript(
    ({ saved, audio }) => {
      const win = window as unknown as Record<string, unknown>;
      win.standInAutoPriorContext = false;
      win.standInMeetings = [saved];
      if (audio)
        win.standInAudio = {
          [saved.title]: [
            {
              part: 0,
              offsetMs: 0,
              tracks: [{ track: 'microphone', durationMs: 600_000 }],
            },
          ],
        };
    },
    { saved, audio },
  );
  await standIn(page);
  if (aiApps)
    await page.evaluate(() => window.historyTest.setAiApps({ on: true }));
  await page.getByRole('button', { name: 'Meetings', exact: true }).click();
  await page
    .getByRole('button', { name: new RegExp('^' + saved.title) })
    .click();
  await expect(
    page.getByRole('heading', { name: /^Transcript/ }),
  ).toBeVisible();
}

// A file's name, a link or an address has nowhere to break.
const word = (length: number) => 'quarterly_plan_'.repeat(20).slice(0, length);
for (const [what, change] of [
  ['title', { title: word(120) }],
  ['folder name', { folder: word(80) }],
  ['speaker name', { speakerNames: { 0: word(80) } }],
  [
    'cue',
    {
      cues: [
        {
          atMs: 9_500,
          kind: 'You could ask',
          question: word(120),
          evidence: word(120),
        },
      ],
    },
  ],
] as const)
  test(`a ${what} that is one long word never widens a saved meeting on a narrow window`, async ({
    page,
  }) => {
    await page.setViewportSize({ width: 390, height: 844 });
    await open(page, change);
    expect(
      await page.evaluate(() => document.documentElement.scrollWidth),
    ).toBeLessThanOrEqual(390);
    // Nor does it run out of its own section.
    expect(
      await page
        .locator('.history > section, .history > header')
        .evaluateAll((parts) =>
          parts
            .filter((part) => part.scrollWidth > part.clientWidth + 1)
            .map((part) => part.textContent?.slice(0, 40)),
        ),
    ).toEqual([]);
    await expect(
      page.getByRole('button', { name: 'Delete meeting…' }),
    ).toBeInViewport({ ratio: 1 });
  });

for (const hasTouch of [true, false])
  test.describe(hasTouch ? 'with a touch screen' : 'with a mouse', () => {
    test.use({ hasTouch });
    test(`a turn’s time that plays it is ${hasTouch ? 'a 44px target' : 'as small as it was'}`, async ({
      page,
    }) => {
      await page.setViewportSize({ width: 390, height: 844 });
      await open(page, {}, { audio: true });
      const times = page.locator('.transcript-play-time');
      await expect(times).toHaveCount(2);
      for (const time of await times.all()) {
        const { width, height } = (await time.boundingBox())!;
        if (hasTouch) {
          expect(height).toBeGreaterThanOrEqual(43.99);
          expect(width).toBeGreaterThanOrEqual(43.99);
        } else expect(height).toBeLessThan(30);
      }
    });
  });

test('a meeting without notes is offered its first ones, and is not told that it has some', async ({
  page,
}) => {
  await open(page, { meetingNotes: undefined });
  const first = page.getByRole('region', {
    name: 'Generate meeting notes',
    exact: true,
  });
  await expect(first).toContainText('This meeting has no meeting notes yet.');
  await expect(page.getByText('Existing notes stay')).toHaveCount(0);
  await first.getByRole('button', { name: 'Review request' }).click();
  await first.getByRole('button', { name: 'Send reviewed request' }).click();
  await expect(
    first.getByRole('textbox', { name: 'Review and edit generated notes' }),
  ).toBeFocused();
  await expect(first).not.toContainText(/regenerate|replac/i);
  await first.getByRole('button', { name: 'Save notes' }).click();
  // Now it has notes, so the next ones would replace them.
  await expect(
    page.getByRole('region', { name: 'Meeting notes', exact: true }),
  ).toBeVisible();
  await expect(
    page.getByRole('region', { name: 'Regenerate meeting notes' }),
  ).toContainText('Existing notes stay until you replace them.');
});

test('View transcript takes the keyboard to the transcript, not only the page', async ({
  page,
}) => {
  await open(page);
  await page.getByRole('button', { name: 'View transcript' }).focus();
  await page.keyboard.press('Enter');
  const heading = page.getByRole('heading', { name: /^Transcript/ });
  await expect(heading).toBeFocused();
  await expect(heading).toBeInViewport();
});

for (const width of [390, 1320])
  test(`the AI apps tick box stands level with its words at ${width} px`, async ({
    page,
  }) => {
    await page.setViewportSize({ width, height: 844 });
    await open(page, {}, { aiApps: true });
    const middle = (part: string) =>
      page
        .locator('.history-ai-apps')
        .locator(part)
        .evaluate((element) => {
          const { top, height } = element.getBoundingClientRect();
          return top + height / 2;
        });
    expect(
      Math.abs((await middle('input')) - (await middle('span'))),
    ).toBeLessThan(1.5);
  });
