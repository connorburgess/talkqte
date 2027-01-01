import AxeBuilder from '@axe-core/playwright';
import { expect, test, type Page } from '@playwright/test';
import { splitWordMatches } from '../src/lib/transcriptSearch';
import type {} from './fixtures/native-microphone';
import type {} from './fixtures/native-meeting-history';

const filler = (count: number, from: number) =>
  Array.from({ length: count }, (_, index) => ({
    atMs: from + index * 10_000,
    label: 'them' as const,
    speakerId: index % 2,
    text: `Fictional remark ${index + 1} about the paint for the east fence.`,
  }));

async function openResults(page: Page, others = 0) {
  await page.addInitScript(
    ({ before, after, others }) => {
      const win = window as typeof window & {
        standInMeetings?: unknown[];
        standInAutoPriorContext?: boolean;
      };
      win.standInAutoPriorContext = false;
      win.standInMeetings = [
        ...Array.from({ length: others }, (_, index) => ({
          title: `Fictional shed inventory ${index + 1}`,
          startedAtMs: Date.UTC(2026, 3, 1 + index),
          durationMs: 60_000,
          sources: 'microphone',
          notes: 'Count every ladder.',
          transcript: [],
          cues: [],
        })),
        {
          title: 'Fictional orchard planning',
          folder: 'Harvest',
          startedAtMs: Date.UTC(2026, 4, 15, 14),
          durationMs: 900_000,
          sources: 'both',
          notes: 'Bring gloves.\n\nAsk about the padlock.\nPack twine.',
          speakerNames: { 0: 'Priya', 1: 'Marco' },
          meetingNotes:
            '# Meeting notes\n\n## Decisions\n\n- Paint the trellis green.\n- Order seed trays.',
          transcript: [
            ...before,
            {
              atMs: 300_000,
              label: 'them',
              speakerId: 0,
              text: 'The brass ladder is behind the shed.',
            },
            {
              atMs: 303_000,
              label: 'you',
              echo: true,
              text: 'The brass ladder and the wheelbarrow are behind the shed.',
            },
            {
              atMs: 310_000,
              label: 'you',
              text: 'I will fetch the brass ladder on Friday.',
            },
            ...after,
          ],
          cues: [
            {
              atMs: 312_000,
              kind: 'You could ask',
              question: 'Which Friday works for the scaffold?',
              evidence: 'I will fetch it on Friday.',
            },
          ],
        },
      ];
    },
    { before: filler(24, 0), after: filler(24, 400_000), others },
  );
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
}

const searchBox = (page: Page) =>
  page.getByRole('searchbox', { name: 'Search meetings' });
const results = (page: Page, title = 'Fictional orchard planning') =>
  page.getByRole('list', { name: `Found in ${title}` });
const change = (page: Page, how: 'edit' | 'delete') =>
  page.evaluate(async (how) => {
    const history = window.historyTest;
    const meeting = history
      .meetings()
      .find((item) => item.title === 'Fictional orchard planning')!;
    // As another window would: the page is not told about the edit.
    if (how === 'edit') history.editNotes('Changed elsewhere.');
    else await history.deleteExternal(meeting.id);
  }, how);

test('splitWordMatches marks every word literally, the longest first', () => {
  expect(
    splitWordMatches('The (Q2) shed, sheds.', ['shed', 'sheds', '(q2)']),
  ).toEqual([
    { text: 'The ', match: false },
    { text: '(Q2)', match: true },
    { text: ' ', match: false },
    { text: 'shed', match: true },
    { text: ', ', match: false },
    { text: 'sheds', match: true },
    { text: '.', match: false },
  ]);
  expect(splitWordMatches('Plain.', [])).toEqual([
    { text: 'Plain.', match: false },
  ]);
});

for (const width of [390, 1320]) {
  test(`a search result opens the meeting at its exact line and Back returns to it at ${width}px`, async ({
    page,
  }) => {
    await page.setViewportSize({ width, height: 800 });
    await openResults(page, 12);
    await searchBox(page).fill('ladder');
    // The results of a meeting far down the list.
    const hit = results(page).getByRole('button', { name: /^Transcript/ });
    await expect(hit).toHaveText(
      'Transcript5:00Priya+1 more lineThe brass ladder is behind the shed.',
    );
    await expect(hit.locator('mark')).toHaveText(['ladder']);
    await hit.scrollIntoViewIfNeeded();
    const top = await page.evaluate(() => window.scrollY);
    expect(top).toBeGreaterThan(0);

    // By keyboard, as with a pointer.
    await hit.focus();
    await page.keyboard.press('Enter');
    const line = page.locator('.transcript-line.is-cited');
    await expect(line).toHaveText('The brass ladder is behind the shed.');
    await expect(line).toBeFocused();
    await expect(line).toBeInViewport({ ratio: 0.95 });
    // The likely echo of that line stays hidden.
    await expect(page.locator('.transcript-segment.is-echo')).toHaveCount(0);
    expect(
      await page.evaluate(
        () => document.documentElement.scrollWidth <= window.innerWidth,
      ),
    ).toBe(true);

    await page.getByRole('button', { name: 'Back to results' }).click();
    await expect(searchBox(page)).toHaveValue('ladder');
    await expect(hit).toBeFocused();
    await expect(hit).toBeInViewport({ ratio: 0.95 });
    expect(
      Math.abs((await page.evaluate(() => window.scrollY)) - top),
    ).toBeLessThan(4);
    expect(
      await page.evaluate(
        () => document.documentElement.scrollWidth <= window.innerWidth,
      ),
    ).toBe(true);
  });
}

test('each place opens at its own line, focused and outlined', async ({
  page,
}) => {
  await openResults(page);
  const open = async (query: string, place: RegExp) => {
    await searchBox(page).fill(query);
    const hits = results(page).locator('.history-hit');
    await expect(hits).toHaveCount(1);
    await expect(hits).toHaveText(place);
    await hits.click();
  };
  const back = () =>
    page.getByRole('button', { name: 'Back to results' }).click();

  await open('padlock', /^Your notes/);
  const own = page.locator('pre .is-found-line');
  await expect(own).toHaveText('Ask about the padlock.');
  await expect(own).toBeFocused();
  // The notes themselves read as they did.
  expect(
    await page.locator('pre.history-text').evaluate((node) => node.textContent),
  ).toBe('Bring gloves.\n\nAsk about the padlock.\nPack twine.');
  await back();

  await open('trellis', /^Meeting notes/);
  const note = page.locator('.is-cited-note-line');
  await expect(note).toHaveText('Paint the trellis green.');
  await expect(note).toBeFocused();
  await back();

  await open('scaffold', /^Cue5:12/);
  const cue = page.locator('.history-cue-item.is-found-line');
  await expect(cue).toContainText('Which Friday works for the scaffold?');
  await expect(cue).toBeFocused();
  await back();

  await open('orchard', /^Title/);
  const title = page.getByRole('heading', { level: 1 });
  await expect(title).toBeFocused();
  await expect(title).toHaveClass(/is-found-line/);
  await back();

  await open('harvest', /^Folder/);
  await expect(page.getByRole('combobox', { name: 'Folder' })).toBeFocused();
  await back();

  // A name opens that person's first line.
  await open('marco', /^Speaker name/);
  await expect(page.locator('.transcript-line.is-cited')).toHaveText(
    'Fictional remark 2 about the paint for the east fence.',
  );
  await back();

  // The notes' first heading repeats the section's own, which is shown.
  await searchBox(page).fill('meeting');
  await results(page)
    .getByRole('button', { name: /^Meeting notes/ })
    .click();
  await expect(
    page.getByRole('heading', { name: 'Meeting notes', exact: true }),
  ).toBeFocused();
});

test('a line hidden as a likely echo is named as one and shown alone', async ({
  page,
}) => {
  await openResults(page);
  await searchBox(page).fill('wheelbarrow');
  const hit = results(page).locator('.history-hit');
  await expect(hit).toHaveText(/^Transcript5:03YouLikely echo/);
  await hit.click();
  const echo = page.locator('.transcript-segment.is-echo');
  await expect(echo).toHaveCount(1);
  await expect(echo.locator('.is-cited')).toBeFocused();
  await expect(echo).toContainText('Likely echo');
});

test('words that share no line are never shown as one match', async ({
  page,
}) => {
  await openResults(page);
  await searchBox(page).fill('gloves brass shed');
  await expect(
    page.getByText(
      'No single line has all 3 words. Closest line in each place:',
    ),
  ).toBeVisible();
  const hits = results(page).locator('.history-hit');
  await expect(hits).toHaveText([
    /^Transcript5:00Priya2 of 3 words/,
    /^Your notes1 of 3 words/,
  ]);
  await hits.nth(1).click();
  await expect(page.locator('pre .is-found-line')).toHaveText('Bring gloves.');
  await page.getByRole('button', { name: 'Back to results' }).click();
  await expect(hits.nth(1)).toBeFocused();

  // One line with every word: only whole matches, and no such sentence.
  await searchBox(page).fill('brass shed');
  await expect(hits).toHaveCount(1);
  await expect(page.getByText('No single line')).toHaveCount(0);
});

test('a meeting changed since the search is not opened at another line', async ({
  page,
}) => {
  await openResults(page);
  await searchBox(page).fill('ladder');
  const hit = results(page).getByRole('button', { name: /^Transcript/ });
  await expect(hit).toBeVisible();
  await change(page, 'edit');
  await hit.click();
  await expect(page.getByRole('alert')).toHaveText(
    '“Fictional orchard planning” changed after this search, so it was not opened. These results are up to date.',
  );
  await expect(page.locator('.transcript-line')).toHaveCount(0);
  await expect(
    page.getByRole('button', { name: /^Fictional orchard planning/ }),
  ).toBeFocused();
  // The refreshed result opens.
  await hit.click();
  await expect(page.locator('.transcript-line.is-cited')).toBeFocused();
  await expect(page.getByRole('alert')).toHaveCount(0);
});

test('a meeting deleted since the search is refused and leaves the results', async ({
  page,
}) => {
  await openResults(page, 1);
  await searchBox(page).fill('ladder');
  const hit = results(page).getByRole('button', { name: /^Transcript/ });
  await expect(hit).toBeVisible();
  // The deletion's own refresh is still under way when the result is chosen.
  await page.evaluate(() => window.historyTest.holdNextListing());
  await change(page, 'delete');
  await hit.click();
  await expect(page.getByRole('alert')).toHaveText(
    'That meeting is no longer saved.',
  );
  await expect(results(page)).toHaveCount(0);
  await expect(results(page, 'Fictional shed inventory 1')).toBeVisible();
  await expect(searchBox(page)).toBeFocused();
  await page.evaluate(() => window.historyTest.releaseListing());
  await expect(results(page)).toHaveCount(0);
});

test('a meeting that cannot be read keeps the results, and choosing again works', async ({
  page,
}) => {
  await openResults(page);
  await searchBox(page).fill('ladder');
  const hit = results(page).getByRole('button', { name: /^Transcript/ });
  await expect(hit).toBeVisible();
  await page.evaluate(() =>
    window.historyTest.failNext('That meeting could not be read.'),
  );
  await hit.click();
  await expect(page.getByRole('alert')).toHaveText(
    'That meeting could not be read.',
  );
  await hit.click();
  await expect(page.locator('.transcript-line.is-cited')).toBeFocused();
});

test('results open during a live call, with Delete still waiting for Stop', async ({
  page,
}) => {
  await openResults(page);
  await page.evaluate(() =>
    window.liveTest.publish({
      live: true,
      status: 'running',
      transcript: [],
      cue: null,
    }),
  );
  await searchBox(page).fill('padlock');
  await results(page).locator('.history-hit').click();
  await expect(page.locator('pre .is-found-line')).toBeFocused();
  await expect(
    page.getByRole('button', { name: 'Delete meeting…', exact: true }),
  ).toBeDisabled();
});

test('excerpts stop after 200 meetings, which the page says; the rest still open', async ({
  page,
}) => {
  await openResults(page, 201);
  await searchBox(page).fill('ladder');
  await expect(page.locator('.history-hits')).toHaveCount(200);
  await expect(
    page.getByText('Excerpts are shown for the first 200 matching meetings.'),
  ).toBeVisible();
  await expect(page.locator('button.history-item')).toHaveCount(202);
  await searchBox(page).fill('ladder brass');
  await expect(page.getByText('Excerpts are shown')).toHaveCount(0);
  // Nothing is left of the results once the search is cleared.
  await searchBox(page).fill('');
  await expect(page.locator('button.history-item')).toHaveCount(202);
  await expect(page.locator('.history-hits')).toHaveCount(0);
});

test('results and the opened line pass axe', async ({ page }) => {
  await openResults(page);
  const check = async () =>
    expect(
      (await new AxeBuilder({ page }).include('.history').analyze()).violations,
    ).toEqual([]);
  await searchBox(page).fill('gloves brass wheelbarrow');
  await expect(page.locator('.history-hits')).toBeVisible();
  await check();
  await results(page)
    .getByRole('button', { name: /^Transcript/ })
    .click();
  await expect(page.locator('.is-cited')).toBeFocused();
  await check();
});
