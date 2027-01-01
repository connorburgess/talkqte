// A saved meeting's page as a whole: long words wrap, turn times can be
// tapped, a meeting without notes is not told that it has some, and the
// keyboard follows a press. Every meeting here is made up.
import { expect, test, type Locator, type Page } from '@playwright/test';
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

const spoken = (count: number) =>
  Array.from({ length: count }, (_, index) => ({
    atMs: index * 4_000,
    endMs: index * 4_000 + 3_000,
    label: index % 2 ? 'them' : 'you',
    ...(index % 2 ? { speakerId: 0 } : {}),
    text: `Shelf ${index} holds the borrowed drills and their chargers.`,
  }));
const viewTranscript = (page: Page) =>
  page.getByRole('button', { name: 'View transcript', exact: true });

for (const width of [390, 1320])
  for (const [what, lines] of [
    ['a short', 2],
    ['a very long', 1_500],
  ] as const)
    test(`View transcript, at the top, takes the page and the keyboard to ${what} transcript at ${width} px`, async ({
      page,
    }) => {
      await page.setViewportSize({ width, height: 844 });
      await open(page, { transcript: spoken(lines) });
      // One, seen as the meeting opens: after what it is, before the actions.
      await expect(viewTranscript(page)).toHaveCount(1);
      await expect(viewTranscript(page)).toBeInViewport({ ratio: 1 });
      // As tall as the narrow page's other controls.
      if (width === 390)
        expect(
          (await viewTranscript(page).boundingBox())!.height,
        ).toBeGreaterThanOrEqual(43.99);
      const top = async (part: Locator) => (await part.boundingBox())!.y;
      expect(await top(viewTranscript(page))).toBeGreaterThan(
        await top(page.locator('.history-meta').first()),
      );
      expect(await top(viewTranscript(page))).toBeLessThan(
        await top(page.getByRole('button', { name: 'Link meetings' })),
      );
      const heading = page.getByRole('heading', { name: /^Transcript/ });
      await viewTranscript(page).focus();
      await page.keyboard.press('Enter');
      await expect(heading).toBeFocused();
      await expect(heading).toBeInViewport();
      // A press does the same as the key.
      await page.evaluate(() => window.scrollTo(0, 0));
      await viewTranscript(page).click();
      await expect(heading).toBeFocused();
      await expect(heading).toBeInViewport();
    });

test('a meeting without a transcript offers no way to one', async ({
  page,
}) => {
  await open(page, { transcript: [] });
  await expect(page.getByText('No transcript lines.')).toBeVisible();
  await expect(viewTranscript(page)).toHaveCount(0);
});

test('View transcript reaches the transcript while its lines are being selected', async ({
  page,
}) => {
  await page.setViewportSize({ width: 390, height: 844 });
  await open(page, { transcript: spoken(40) });
  await page.getByRole('button', { name: 'Select lines', exact: true }).click();
  await viewTranscript(page).click();
  const heading = page.getByRole('heading', {
    name: 'Select the lines to ask about',
  });
  await expect(heading).toBeFocused();
  await expect(heading).toBeInViewport();
});

for (const hasTouch of [true, false])
  test.describe(hasTouch ? 'on a touch screen' : 'with a pointer', () => {
    test.use({ hasTouch });
    test(`View transcript is quieter than the actions${hasTouch ? ', and a 44px target' : ''}`, async ({
      page,
    }) => {
      await open(page);
      const look = (button: Locator) =>
        button.evaluate((element) => {
          const style = getComputedStyle(element);
          return {
            border: parseFloat(style.borderTopWidth),
            underlined: style.textDecorationLine === 'underline',
          };
        });
      expect(await look(viewTranscript(page))).toEqual({
        border: 0,
        underlined: true,
      });
      expect(
        (await look(page.getByRole('button', { name: 'Rename', exact: true })))
          .border,
      ).toBeGreaterThan(0);
      if (hasTouch) {
        const { width, height } = (await viewTranscript(page).boundingBox())!;
        expect(height).toBeGreaterThanOrEqual(43.99);
        expect(width).toBeGreaterThanOrEqual(43.99);
        await viewTranscript(page).tap();
        await expect(
          page.getByRole('heading', { name: /^Transcript/ }),
        ).toBeFocused();
      }
    });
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

for (const width of [390, 1320])
  for (const [what, change] of [
    ['a full meeting', {}],
    ['a title that is one long word', { title: word(120) }],
    [
      'a nearly empty meeting',
      { notes: '', meetingNotes: undefined, transcript: [] },
    ],
  ] as const)
    test(`${what} says what it is before what can be done with it, to the eye, to Tab and in the page, at ${width} px`, async ({
      page,
      browserName,
    }) => {
      await page.setViewportSize({ width, height: 844 });
      await open(page, change);
      const inOrder = [
        page.getByRole('button', { name: 'Back to meetings' }),
        page.getByRole('heading', { level: 1 }),
        page.locator('.history-meta').first(),
        page.getByRole('button', { name: 'Link meetings' }),
        page.getByRole('heading', { name: 'Your notes' }),
      ];
      // To the eye: each starts below the end of the one before it.
      const boxes = await Promise.all(
        inOrder.map(async (part) => (await part.boundingBox())!),
      );
      for (const [index, box] of boxes.entries())
        if (index)
          expect(box.y).toBeGreaterThanOrEqual(
            boxes[index - 1].y + boxes[index - 1].height - 1,
          );
      // In the page, which is what a screen reader follows.
      const handles = await Promise.all(
        inOrder.map(async (part) => (await part.elementHandle())!),
      );
      for (const [index, handle] of handles.entries())
        if (index)
          expect(
            await handle.evaluate(
              (element, before) =>
                !!(
                  before.compareDocumentPosition(element) &
                  Node.DOCUMENT_POSITION_FOLLOWING
                ),
              handles[index - 1],
            ),
          ).toBe(true);
      // To Tab: the actions are met in the order they are seen.
      const tab =
        browserName === 'webkit' && process.platform === 'darwin'
          ? 'Alt+Tab'
          : 'Tab';
      await expect(inOrder[0]).toBeFocused();
      const actions = page.locator('.history-detail-actions button');
      await expect(actions).toHaveCount(5);
      await expect(async () => {
        await page.keyboard.press(tab);
        await expect(actions.first()).toBeFocused({ timeout: 200 });
      }).toPass({ timeout: 2_000 });
      let last = { x: -1, y: -1 };
      for (const action of await actions.all()) {
        await expect(action).toBeFocused();
        const { x, y } = (await action.boundingBox())!;
        expect(y > last.y + 1 || x > last.x).toBe(true);
        last = { x, y };
        await page.keyboard.press(tab);
      }
    });

for (const width of [390, 1320])
  test(`what each action opens is in view, and closing it goes back to that action, at ${width} px`, async ({
    page,
  }) => {
    await page.setViewportSize({ width, height: 844 });
    await open(page);
    const action = (name: string) =>
      page
        .locator('.history-detail-actions')
        .getByRole('button', { name, exact: true });

    await action('Rename').click();
    const field = page.getByRole('textbox', { name: 'Meeting title' });
    await expect(field).toBeFocused();
    await expect(field).toBeInViewport({ ratio: 1 });
    await page.getByRole('button', { name: 'Cancel', exact: true }).click();
    await expect(action('Rename')).toBeFocused();

    await action('Delete meeting…').click();
    const sure = page.getByRole('group', { name: /^Delete “/ });
    await expect(sure).toBeFocused();
    await expect(sure).toBeInViewport({ ratio: 1 });
    // The question is asked right under the actions, over the rest.
    expect((await sure.boundingBox())!.y).toBeLessThan(
      (await page.getByRole('heading', { name: 'Your notes' }).boundingBox())!
        .y,
    );
    await sure.getByRole('button', { name: 'Cancel' }).click();
    await expect(action('Delete meeting…')).toBeFocused();

    await action('Export Markdown…').click();
    await page
      .getByRole('dialog')
      .getByRole('button', { name: 'Cancel', exact: true })
      .click();
    await expect(action('Export Markdown…')).toBeFocused();

    await action('Link meetings').click();
    await expect(page.getByRole('dialog')).toBeVisible();
    await page.keyboard.press('Escape');
    await expect(action('Link meetings')).toBeFocused();

    await action('Archive').focus();
    await page.keyboard.press('Enter');
    await expect(action('Unarchive')).toBeVisible();
    await expect(page.locator('.history-meta').first()).toContainText(
      'Archived',
    );
  });
