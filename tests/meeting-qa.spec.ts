import { expect, test, type Page } from '@playwright/test';
import AxeBuilder from '@axe-core/playwright';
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
test('opening is free of sends; inline Send authorizes the displayed excerpt and citations navigate', async ({
  page,
}) => {
  await open(page);
  await expect(
    page.getByText('Send to Anthropic · fictional-model.'),
  ).toBeVisible();
  expect(
    await page.evaluate(
      () =>
        window.qaTest.calls.filter((c) => c.command === 'ask_question').length,
    ),
  ).toBe(0);
  await input(page).fill('What did we choose?');
  await send(page).click();
  await expect(
    page.getByText('The team chose a Saturday greenhouse check.'),
  ).toBeVisible();
  await page
    .getByRole('button', { name: 'Transcript 0:01', exact: true })
    .press('Enter');
  await expect(page.getByRole('tab', { name: /Transcript/ })).toHaveAttribute(
    'aria-selected',
    'true',
  );
  await expect(page.locator('#transcript-line-qa-1')).toBeFocused();
  await expect(page.getByRole('button', { name: 'Back to Notes' })).toHaveCount(
    0,
  );
  await page.getByRole('button', { name: 'Back to Ask' }).press('Enter');
  await expect(input(page)).toBeFocused();
});
test('whole transcript includes the beginning and its exact citation remains navigable after grouping', async ({
  page,
}) => {
  await open(page, 236);
  await page.getByText('Transcript scope and cost').click();
  await expect(
    page.getByText(/Uses all 236 available transcript lines/),
  ).toBeVisible();
  await expect(page.getByText(/No tail-only fallback/)).toBeVisible();
  await page.evaluate(() =>
    window.qaTest.answer({
      answer: 'The greenhouse discussion began with the opening check.',
      insufficient: false,
      citations: ['qa-0'],
    }),
  );
  await input(page).fill('What was discussed at the beginning?');
  await send(page).click();
  await expect(page.locator('.ask-entry')).toHaveCount(1);
  await page
    .getByRole('button', { name: 'Transcript 0:00', exact: true })
    .click();
  await expect(page.locator('#transcript-line-qa-0')).toBeFocused();
});
test('follow-up scope discloses prior exchanges and whole-pair omission; clear never sends', async ({
  page,
}) => {
  await open(page);
  for (let i = 0; i < 4; i++) {
    await input(page).fill(
      i === 0 ? 'What was chosen?' : `Explain that choice ${i}.`,
    );
    await send(page).click();
    await expect(page.locator('.ask-entry')).toHaveCount(i + 1);
    await expect(
      page.getByText(new RegExp(`plus ${Math.min(i + 1, 3)} prior exchanges?`)),
    ).toBeVisible();
  }
  await page.getByText('Transcript scope and cost').click();
  await expect(page.getByText(/1 earlier exchange is excluded/)).toBeVisible();
  await expect(
    page.getByText(/only transcript lines are evidence/),
  ).toBeVisible();
  const before = await page.evaluate(
    () =>
      window.qaTest.calls.filter((c) => c.command === 'ask_question').length,
  );
  await page.getByRole('button', { name: 'Clear conversation' }).click();
  await expect(page.locator('.ask-entry')).toHaveCount(0);
  await expect(page.getByText(/budget allowances are unchanged/)).toBeVisible();
  expect(
    await page.evaluate(
      () =>
        window.qaTest.calls.filter((c) => c.command === 'ask_question').length,
    ),
  ).toBe(before);
});
test('held answer can be cancelled; errors retain the question for retry', async ({
  page,
}) => {
  await open(page);
  await page.evaluate(() => window.qaTest.hold());
  await input(page).fill('What was chosen?');
  await send(page).click();
  await expect(
    page.getByRole('button', { name: 'Cancel answer' }),
  ).toBeVisible();
  await page.getByRole('button', { name: 'Cancel answer' }).click();
  await expect(input(page)).toHaveValue('What was chosen?');
  await expect(
    page.getByRole('status').filter({ hasText: 'Stopped waiting' }),
  ).toBeVisible();
  await page.evaluate(() =>
    window.qaTest.fail('The provider is offline. Retry when connected.'),
  );
  await send(page).click();
  await expect(
    page
      .getByRole('alert')
      .filter({ hasText: 'The provider is offline. Retry when connected.' }),
  ).toBeFocused();
  await expect(input(page)).toHaveValue('What was chosen?');
  await send(page).click();
  await expect(
    page.getByText('The team chose a Saturday greenhouse check.'),
  ).toBeVisible();
});
test('IME Enter does not submit; modifier Enter sends; long narrow answer remains accessible', async ({
  page,
}) => {
  await page.setViewportSize({ width: 390, height: 844 });
  await open(page);
  await page.evaluate(() =>
    window.qaTest.answer({
      answer: 'The fictional team compared the greenhouse options. '.repeat(35),
      insufficient: false,
      citations: ['qa-1'],
    }),
  );
  await input(page).fill('Summarize the tradeoff.');
  await input(page).dispatchEvent('keydown', {
    key: 'Enter',
    ctrlKey: true,
    isComposing: true,
  });
  expect(
    await page.evaluate(
      () =>
        window.qaTest.calls.filter((c) => c.command === 'ask_question').length,
    ),
  ).toBe(0);
  await input(page).press('Control+Enter');
  await expect(page.locator('.ask-entry')).toHaveCount(1);
  expect(
    await page.evaluate(
      () => document.documentElement.scrollWidth <= innerWidth,
    ),
  ).toBe(true);
  const audit = await new AxeBuilder({ page })
    .include('.meeting-ask')
    .analyze();
  expect(audit.violations).toEqual([]);
});
test('new speech preserves scroll position while reading earlier transcript', async ({
  page,
}) => {
  await open(page, 100);
  await page.getByRole('tab', { name: /Transcript/ }).click();
  await page.locator('#transcript-line-qa-20').scrollIntoViewIfNeeded();
  const before = await page
    .locator('#transcript-line-qa-20')
    .evaluate((el) => el.getBoundingClientRect().top);
  await page.evaluate(() =>
    window.liveTest.publish({
      transcript: Array.from({ length: 110 }, (_, i) => ({
        id: `qa-${i}`,
        atMs: i * 1000,
        speaker: 'Speaker',
        text:
          i === 1
            ? 'We chose a Saturday greenhouse check.'
            : `Fictional greenhouse discussion ${i}.`,
      })),
    }),
  );
  const after = await page
    .locator('#transcript-line-qa-20')
    .evaluate((el) => el.getBoundingClientRect().top);
  expect(Math.abs(after - before)).toBeLessThan(3);
});

test('explicit dock launcher opens notebook scope only; a main navigation event focuses Ask without sending', async ({
  page,
}) => {
  await open(page);
  await page.getByRole('tab', { name: 'Notes', exact: true }).click();
  await page.evaluate(() => window.qaTest.openPanel('ask'));
  await expect(input(page)).toBeFocused();
  expect(
    await page.evaluate(
      () =>
        window.qaTest.calls.filter((c) => c.command === 'ask_question').length,
    ),
  ).toBe(0);
  await page.goto('/?window=cue&live');
  await page.evaluate(() => window.liveTest.start());
  // The notebook's Transcript and Ask open from the companion's transcript
  // peek, one step from the bar.
  await page.setViewportSize({ width: 320, height: 76 });
  const peekToggle = page.locator(
    'header.companion-bar .companion-transcript-toggle',
  );
  await expect(peekToggle).toBeInViewport({ ratio: 1 });
  const box = await peekToggle.boundingBox();
  expect(box!.width).toBeGreaterThanOrEqual(44);
  expect(box!.height).toBeGreaterThanOrEqual(44);
  await page.setViewportSize({ width: 320, height: 232 });
  await peekToggle.click();
  const launcher = page.getByRole('button', {
    name: 'Open in notebook',
    exact: true,
  });
  await launcher.click();
  expect(
    await page.evaluate(
      () =>
        window.qaTest.calls
          .filter((c) => c.command === 'open_meeting_panel')
          .at(-1)?.args,
    ),
  ).toEqual({ panel: 'transcript' });
  expect(
    await page.evaluate(
      () =>
        window.qaTest.calls.filter((c) => c.command === 'ask_question').length,
    ),
  ).toBe(0);
});

for (const area of ['history', 'notebook', 'history at its limit']) {
  test(`a follow-up respects scrolling away from a focused source in the ${area}`, async ({
    page,
  }) => {
    if (area === 'notebook')
      await page.setViewportSize({ width: 390, height: 560 });
    await open(page);
    const entries = page.locator('.ask-entry');
    const full = area === 'history at its limit';
    const total = full ? 10 : 5;
    for (let i = 1; i <= total; i++) {
      await input(page).fill(`Greenhouse ${i}?`);
      await send(page).press('Enter');
      await expect(entries).toHaveCount(i);
    }
    await page.evaluate(() => window.qaTest.hold());
    await input(page).fill('Which bench?');
    await send(page).press('Enter');
    await expect(
      page.getByRole('button', { name: 'Cancel answer' }),
    ).toBeVisible();
    const source = entries.first().getByRole('button', { name: /Show source/ });
    await source.press('Enter');
    const hide = entries.first().getByRole('button', { name: /Hide source/ });
    await expect(hide).toBeInViewport();
    const history = page.locator('.ask-history');
    if (area !== 'notebook') {
      await history.evaluate((el) => {
        el.scrollTop = el.scrollHeight;
      });
    } else {
      // Leave room for the form to shrink when the pending state ends.
      await page
        .getByRole('button', { name: 'Cancel answer' })
        .evaluate((el) => el.scrollIntoView({ block: 'center' }));
    }
    await expect(hide).toBeFocused();
    await expect(hide).not.toBeInViewport();
    const reading = page.getByRole('heading', { name: `Greenhouse ${total}?` });
    const position = () =>
      reading.evaluate((el) => el.getBoundingClientRect().top);
    const before = await position();
    await page.evaluate(() => window.qaTest.release());
    await expect(
      page.getByRole('heading', { name: 'Which bench?' }),
    ).toHaveCount(1);
    const target = full ? entries.first().getByRole('heading') : hide;
    await expect(target).toBeFocused();
    expect(Math.abs((await position()) - before)).toBeLessThan(1);
    await expect(target).not.toBeInViewport();
  });
}

test('a pending follow-up keeps the cited answer in view as history rolls over', async ({
  page,
}) => {
  await open(page);
  const entry = (number: number) =>
    page.locator('.ask-entry').filter({
      has: page.getByRole('heading', {
        name: `Greenhouse ${number}?`,
        exact: true,
      }),
    });
  async function ask(number: number) {
    await input(page).fill(`Greenhouse ${number}?`);
    await send(page).press('Enter');
    await expect(entry(number)).toHaveCount(1);
  }
  for (let number = 1; number <= 10; number++) await ask(number);
  await page.evaluate(() => window.qaTest.hold());
  await input(page).fill('Greenhouse 11?');
  await send(page).press('Enter');
  await expect(
    page.getByRole('button', { name: 'Cancel answer' }),
  ).toBeVisible();
  await entry(3)
    .getByRole('button', { name: /Show source/ })
    .press('Enter');
  const hide = entry(3).getByRole('button', { name: /Hide source/ });
  await expect(hide).toBeFocused();
  await expect(hide).toBeInViewport();
  await page.evaluate(() => window.qaTest.release());
  await expect(entry(11)).toHaveCount(1);
  await expect(entry(1)).toHaveCount(0);
  await expect(hide).toBeFocused();
  await expect(hide).toBeInViewport();
  await expect(entry(3).locator('blockquote')).toBeVisible();

  // The oldest answer itself is now the one being read.
  await page.evaluate(() => window.qaTest.hold());
  await input(page).fill('Greenhouse 12?');
  await send(page).press('Enter');
  await expect(
    page.getByRole('button', { name: 'Cancel answer' }),
  ).toBeVisible();
  await entry(2)
    .getByRole('button', { name: /Show source/ })
    .press('Enter');
  await page.evaluate(() => window.qaTest.release());
  await expect(entry(12)).toHaveCount(1);
  await expect(entry(2)).toHaveCount(0);
  const first = entry(3).getByRole('heading');
  await expect(first).toBeFocused();
  await expect(first).toBeInViewport();
  await expect(hide).toBeVisible();
});

test('new answers scroll to the top of the new answer on first and follow-up turns', async ({
  page,
}) => {
  await open(page);
  const firstLead = 'First answer opening line for the greenhouse schedule.';
  const firstLong = [
    firstLead,
    ...Array.from(
      { length: 10 },
      (_, i) =>
        `Fictional greenhouse schedule detail paragraph ${i + 1} covering watering windows, bench spacing, and Saturday volunteer coverage.`,
    ),
  ].join('\n\n');
  await page.evaluate(
    (answer) =>
      window.qaTest.answer({
        answer,
        insufficient: false,
        citations: ['qa-1'],
      }),
    firstLong,
  );
  await input(page).fill('Explain the greenhouse schedule.');
  await send(page).click();
  await expect(page.locator('.ask-entry')).toHaveCount(1);

  const history = page.locator('.ask-history');
  const firstLayout = await history.evaluate((el) => {
    const entry = el.querySelector('.ask-entry')!;
    const firstPara = entry.querySelector('.ask-answer > p')!;
    const hRect = el.getBoundingClientRect();
    const eRect = entry.getBoundingClientRect();
    const pRect = firstPara.getBoundingClientRect();
    return {
      overflows: el.scrollHeight > el.clientHeight + 40,
      scrollTop: el.scrollTop,
      entryOffsetFromTop: eRect.top - hRect.top,
      firstParaTop: pRect.top - hRect.top,
      clientHeight: el.clientHeight,
    };
  });
  expect(firstLayout.overflows).toBe(true);
  expect(firstLayout.scrollTop).toBeLessThan(2);
  expect(Math.abs(firstLayout.entryOffsetFromTop)).toBeLessThan(2);
  expect(firstLayout.firstParaTop).toBeGreaterThanOrEqual(0);
  expect(firstLayout.firstParaTop).toBeLessThan(firstLayout.clientHeight * 0.5);

  // Reader scrolls mid-way through the first answer before asking a follow-up.
  await history.evaluate((el) => {
    el.scrollTop = 120;
    el.dispatchEvent(new Event('scroll', { bubbles: true }));
  });

  const followLead = 'Follow-up opening line about open risks.';
  const followLong = [
    followLead,
    ...Array.from(
      { length: 10 },
      (_, i) =>
        `Fictional follow-up risk paragraph ${i + 1} describing sensor calibration, frost cloth stock, and Sunday shift handoffs.`,
    ),
  ].join('\n\n');
  await page.evaluate(
    (answer) =>
      window.qaTest.answer({
        answer,
        insufficient: false,
        citations: ['qa-1'],
      }),
    followLong,
  );
  await input(page).fill('What remains uncertain?');
  await send(page).click();
  await expect(page.locator('.ask-entry')).toHaveCount(2);

  const followLayout = await history.evaluate((el) => {
    const entries = el.querySelectorAll('.ask-entry');
    const second = entries[1]!;
    const secondFirstPara = second.querySelector('.ask-answer > p')!;
    const hRect = el.getBoundingClientRect();
    const sRect = second.getBoundingClientRect();
    const pRect = secondFirstPara.getBoundingClientRect();
    return {
      scrollTop: el.scrollTop,
      maxScrollTop: el.scrollHeight - el.clientHeight,
      secondOffsetFromTop: sRect.top - hRect.top,
      firstParaTop: pRect.top - hRect.top,
      clientHeight: el.clientHeight,
    };
  });
  expect(followLayout.scrollTop).toBeGreaterThan(0);
  // Not jumped all the way to the bottom of the long follow-up answer.
  expect(followLayout.scrollTop).toBeLessThan(followLayout.maxScrollTop - 40);
  expect(Math.abs(followLayout.secondOffsetFromTop)).toBeLessThan(2);
  expect(followLayout.firstParaTop).toBeGreaterThanOrEqual(0);
  expect(followLayout.firstParaTop).toBeLessThan(
    followLayout.clientHeight * 0.5,
  );
});

test('multi-paragraph and bulleted Ask answers render as clean paragraphs and lists', async ({
  page,
}) => {
  await open(page);
  const formattedAnswer = [
    'The fictional team aligned on the Saturday greenhouse check.',
    '',
    '- Confirm thermometer placement on the shaded shelf.',
    '- Share the weekend volunteer rota by Thursday.',
    '* Keep frost cloth near the north door.',
    '',
    'No outside vendors or <script> tags were added.',
  ].join('\n');
  await page.evaluate(
    (answer) =>
      window.qaTest.answer({
        answer,
        insufficient: false,
        citations: ['qa-1'],
      }),
    formattedAnswer,
  );
  await input(page).fill('Summarize the decisions and next steps.');
  await send(page).click();
  await expect(page.locator('.ask-entry')).toHaveCount(1);

  const answerBox = page.locator('.ask-entry .ask-answer');
  const paragraphs = answerBox.locator(':scope > p');
  const lists = answerBox.locator(':scope > ul');
  const items = lists.locator(':scope > li');

  await expect(paragraphs).toHaveCount(2);
  await expect(paragraphs.nth(0)).toHaveText(
    'The fictional team aligned on the Saturday greenhouse check.',
  );
  await expect(paragraphs.nth(1)).toHaveText(
    'No outside vendors or <script> tags were added.',
  );
  await expect(lists).toHaveCount(1);
  await expect(items).toHaveCount(3);
  await expect(items.nth(0)).toHaveText(
    'Confirm thermometer placement on the shaded shelf.',
  );
  await expect(items.nth(1)).toHaveText(
    'Share the weekend volunteer rota by Thursday.',
  );
  await expect(items.nth(2)).toHaveText(
    'Keep frost cloth near the north door.',
  );
  await expect(answerBox.locator('script')).toHaveCount(0);
});

async function savedMeeting(page: Page) {
  await open(page);
  return selectSavedMeeting(page);
}
async function selectSavedMeeting(page: Page) {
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
test('saved Ask excludes likely echoes and keeps original line positions for citations', async ({
  page,
}) => {
  const id = await savedMeeting(page);
  await expect(
    page.getByText(
      /Uses all 234 available transcript lines from this saved meeting/,
    ),
  ).toBeVisible();
  await expect(page.locator('#ask-scope')).not.toContainText(
    /Last prepared line|Newer lines are excluded|visible transcript may differ/,
  );
  const transcript = page.locator('#saved-meeting-transcript');
  const view = page.getByRole('button', {
    name: 'View transcript',
    exact: true,
  });
  const echoes = transcript.getByText('Likely echo', { exact: true });
  await view.click();
  await expect(echoes).toHaveCount(0);
  await expect(
    transcript.getByText(
      'Put the greenhouse thermometer on the shaded shelf.',
      { exact: true },
    ),
  ).toHaveCount(1);
  await page.evaluate(() =>
    window.qaTest.answer({
      answer: 'Put the thermometer on the shaded shelf. Check again on Friday.',
      insufficient: false,
      citations: ['saved-line-1', 'saved-line-2'],
    }),
  );
  await input(page).fill('What was the first observation?');
  await send(page).click();
  const sent = await page.evaluate(
    () =>
      window.qaTest.calls.filter((c) => c.command === 'ask_question').at(-1)
        ?.args,
  );
  expect(sent).toMatchObject({ saved: { id, revision: 1 } });
  for (const index of [1, 2]) {
    await page
      .getByRole('button', { name: `Transcript 0:0${index}`, exact: true })
      .click();
    await expect(
      page.locator(`#saved-transcript-${id}-1-saved-line-${index}`),
    ).toBeFocused();
    await expect(echoes).toHaveCount(0);
  }
  await transcript
    .getByRole('button', { name: 'Show 2 likely echo lines' })
    .click();
  await view.click();
  await expect(echoes).toHaveCount(2);
  await expect(transcript.locator('[id$="-saved-line-3"]')).toHaveText(
    'Friday?',
  );
  await transcript
    .getByRole('button', { name: 'Hide 2 likely echo lines' })
    .click();
  await expect(echoes).toHaveCount(0);
  expect(
    await page.evaluate(
      () =>
        window.qaTest.calls.filter((c) => c.command === 'ask_question').length,
    ),
  ).toBe(1);
});
test('a saved meeting with only likely echoes has no Ask scope', async ({
  page,
}) => {
  await open(page);
  await page.evaluate(() =>
    window.historyTest.add({
      title: 'Fictional garden echo',
      startedAtMs: Date.UTC(2026, 0, 3),
      durationMs: 2000,
      sources: 'both',
      notes: '',
      cues: [],
      transcript: [{ atMs: 1000, label: 'you', echo: true, text: 'Friday?' }],
    }),
  );
  await page.getByRole('button', { name: 'Meetings', exact: true }).click();
  await page
    .locator('.history-item')
    .filter({ hasText: 'Fictional garden echo' })
    .click();
  await expect(page.locator('.meeting-ask').getByRole('alert')).toBeVisible();
  await expect(page.locator('#ask-scope')).toHaveCount(0);
  await input(page).fill('What day?');
  await expect(send(page)).toBeDisabled();
  expect(await sentTickets(page)).toHaveLength(0);
});

test('a pending citation cannot focus the same line after reopening the same revision', async ({
  page,
}) => {
  const id = await savedMeeting(page);
  await page.evaluate(() =>
    window.qaTest.answer({
      answer: 'The thermometer belongs on the shaded shelf.',
      insufficient: false,
      citations: ['saved-line-1'],
    }),
  );
  await input(page).fill('Where does the thermometer belong?');
  await send(page).click();
  const citation = page.getByRole('button', {
    name: 'Transcript 0:01',
    exact: true,
  });
  await expect(citation).toBeEnabled();
  // Hold only frames queued by this click. Navigation and its own focus frames run normally.
  const release = await citation.evaluateHandle((button) => {
    const frames: FrameRequestCallback[] = [];
    const original = window.requestAnimationFrame;
    window.requestAnimationFrame = (callback) => frames.push(callback);
    try {
      (button as HTMLButtonElement).click();
      if (frames.length !== 1)
        throw new Error('Expected citation focus to be scheduled');
      frames.shift()!(performance.now());
      if (frames.length !== 1) throw new Error('Expected final focus frame');
    } finally {
      window.requestAnimationFrame = original;
    }
    return () => frames.shift()!(performance.now());
  });
  const back = page.getByRole('button', {
    name: 'Back to meetings',
    exact: true,
  });
  await back.click();
  await page
    .locator('.history-item')
    .filter({ hasText: 'Fictional greenhouse review' })
    .click();
  await expect(back).toBeFocused();
  await expect(
    page.locator(`#saved-transcript-${id}-1-saved-line-1`),
  ).toBeVisible();
  await release.evaluate((run) => run());
  await expect(back).toBeFocused();
  await release.dispose();
});

test('editing a saved meeting retires held answer and old revision citations instead of remapping them', async ({
  page,
}) => {
  const id = await savedMeeting(page);
  await page.evaluate(() => window.qaTest.hold());
  await input(page).fill('Summarize the greenhouse review.');
  await send(page).click();
  await expect(
    page.getByRole('button', { name: 'Cancel answer' }),
  ).toBeVisible();
  await page.getByRole('button', { name: 'Rename', exact: true }).click();
  await page
    .getByRole('textbox', { name: 'Meeting title' })
    .fill('Fictional renamed greenhouse review');
  await page.getByRole('button', { name: 'Save title' }).click();
  await expect(
    page.getByRole('heading', {
      name: 'Fictional renamed greenhouse review',
      exact: true,
    }),
  ).toBeVisible();
  await expect(page.locator('.ask-entry')).toHaveCount(0);
  await expect(
    page.locator(`#saved-transcript-${id}-1-saved-line-1`),
  ).toHaveCount(0);
  await expect(page.getByRole('button', { name: 'Cancel answer' })).toHaveCount(
    0,
  );
});
test('over-limit scope disables Send and explains refusal without a tail fallback', async ({
  page,
}) => {
  await open(page);
  await page.evaluate(() =>
    window.qaTest.scopeError(
      'This whole transcript exceeds the 512 KiB Ask request limit. No excerpt or request was sent.',
    ),
  );
  await page.getByRole('button', { name: 'Use latest transcript' }).click();
  await input(page).fill('Assess the whole meeting.');
  await expect(send(page)).toBeDisabled();
  await expect(
    page
      .getByRole('alert')
      .filter({ hasText: 'No excerpt or request was sent.' }),
  ).toBeVisible();
  expect(
    await page.evaluate(
      () =>
        window.qaTest.calls.filter((c) => c.command === 'ask_question').length,
    ),
  ).toBe(0);
});

test('hour-long (~200 KiB) transcript prepares and sends under the raised 512 KiB and $5 limits', async ({
  page,
}) => {
  await open(page);
  await page.evaluate(() =>
    window.liveTest.publish({
      live: true,
      status: 'running',
      transcript: Array.from({ length: 1_800 }, (_, i) => ({
        id: `qa-${i}`,
        atMs: i * 2_000,
        speaker: 'Speaker',
        text: `Fictional planning update ${i}: keep queue retries bounded and rollback clear.`,
      })),
    }),
  );
  await page.getByRole('button', { name: 'Use latest transcript' }).click();
  await expect(
    page.getByText(/Uses all 1800 available transcript lines/),
  ).toBeVisible();
  await page.getByText('Transcript scope and cost').click();
  await expect(page.locator('#ask-scope')).toContainText(
    '20 sends and $5 cumulative worst-case estimate.',
  );
  await expect(page.locator('#ask-scope')).toContainText(
    'The complete serialized request must fit 512 KiB and its cost limit.',
  );
  await input(page).fill('What did we choose?');
  await send(page).click();
  await expect(
    page.getByText('The team chose a Saturday greenhouse check.'),
  ).toBeVisible();
  expect(
    await page.evaluate(
      () =>
        window.qaTest.calls.filter((c) => c.command === 'ask_question').length,
    ),
  ).toBe(1);
});

async function releaseHistory(page: Page) {
  await page.evaluate(async () => {
    window.qaTest.releaseHistory();
    await new Promise(requestAnimationFrame);
    await new Promise(requestAnimationFrame);
  });
}

test('overlapping history keeps repeated questions on distinct tickets exactly once', async ({
  page,
}) => {
  await open(page);
  await page.getByRole('tab', { name: /Transcript/ }).click();
  await page.evaluate(() => window.qaTest.holdHistory());
  await page.getByRole('tab', { name: 'Ask', exact: true }).click();
  for (const count of [1, 2]) {
    await input(page).fill('Which day?');
    await send(page).click();
    await expect(page.locator('.ask-entry')).toHaveCount(count);
    // The history read sees the first answer but arrives after the second.
    if (count === 1) await page.evaluate(() => window.qaTest.captureHistory());
  }
  await releaseHistory(page);
  await expect(page.locator('.ask-entry h3')).toHaveText([
    'Which day?',
    'Which day?',
  ]);
});

for (const source of ['current', 'saved']) {
  test(`late ${source} history keeps the new answer and its citation`, async ({
    page,
  }) => {
    await open(page);
    await page.getByRole('tab', { name: /Transcript/ }).click();
    await page.evaluate(() => window.qaTest.holdHistory());
    if (source === 'current') {
      await page.getByRole('tab', { name: 'Ask', exact: true }).click();
    } else {
      await selectSavedMeeting(page);
      await page.evaluate(() =>
        window.qaTest.answer({
          answer: 'Use the shaded shelf.',
          insufficient: false,
          citations: ['saved-line-1'],
        }),
      );
    }
    await input(page).fill('What did we decide?');
    await send(page).click();
    const entry = page.locator('.ask-entry');
    await expect(entry).toHaveCount(1);
    await expect(page.locator('#ask-scope')).toContainText('1 prior exchange');
    await input(page).fill('Why?');
    await releaseHistory(page);
    await expect(entry.locator('h3')).toHaveText(['What did we decide?']);
    await expect(input(page)).toHaveValue('Why?');
    await entry
      .getByRole('button', { name: 'Transcript 0:01', exact: true })
      .press('Enter');
    await expect(
      page.locator(
        source === 'current'
          ? '#transcript-line-qa-1'
          : '#saved-meeting-transcript [id$="-saved-line-1"]',
      ),
    ).toBeFocused();
  });
}

test('ending the current meeting retains accepted conversation for an explicit follow-up', async ({
  page,
}) => {
  await open(page, 236);
  await input(page).fill('What did we choose?');
  await send(page).click();
  await expect(page.locator('.ask-entry')).toHaveCount(1);
  await expect(page.getByText(/plus 1 prior exchange/)).toBeVisible();
  await page.evaluate(() => window.liveTest.publish({ status: 'ended' }));
  await expect(page.locator('.ask-entry')).toHaveCount(1);
  await expect(
    page.getByText(/Uses all 236 available transcript lines/),
  ).toBeVisible();
  await expect(page.getByText(/plus 1 prior exchange/)).toBeVisible();
  await input(page).fill('Why that choice?');
  await send(page).click();
  await expect(page.locator('.ask-entry')).toHaveCount(2);
});

for (const width of [390, 1440]) {
  async function askBeforeCorrection(page: Page) {
    await page.setViewportSize({ width, height: 844 });
    await open(page);
    const friday = {
      id: 'delivery',
      atMs: 720000,
      speaker: 'Alex',
      text: 'Delivery is Friday.',
    };
    const end = {
      ...friday,
      id: 'packing',
      atMs: 740000,
      text: 'Packing is ready.',
    };
    const monday = {
      ...friday,
      id: 'correction',
      atMs: 755000,
      text: 'Correction, delivery is Monday.',
    };
    const publish = (...lines: (typeof friday)[]) =>
      page.evaluate(
        (transcript) => window.liveTest.publish({ transcript }),
        lines,
      );
    const sends = () =>
      page.evaluate(
        () =>
          window.qaTest.calls.filter((c) => c.command === 'ask_question')
            .length,
      );
    const refresh = page.getByRole('button', { name: 'Use latest transcript' });
    const labels = page.locator('.ask-answer-label');
    const first = labels.first();
    const original = 'Model answer · Last line sent 12:20';
    const updated = original + ' · Newer lines available';
    await publish(friday, end);
    await refresh.click();
    await page.evaluate(() => {
      window.qaTest.answer({
        answer: 'Friday.',
        citations: ['delivery'],
        insufficient: false,
      });
      window.qaTest.hold();
    });
    await input(page).fill('When is delivery?');
    await send(page).press('Enter');
    await expect.poll(sends).toBe(1);
    await publish(friday, end, monday);
    await page.evaluate(() => window.qaTest.release());
    await expect(first).toHaveText(updated);
    await refresh.click();
    await expect(
      page.getByText(/Uses all 3 available transcript lines/),
    ).toBeVisible();
    await expect(first).toHaveText(updated);
    expect(
      await first.evaluate(
        (el) =>
          el.scrollWidth <= el.clientWidth &&
          el.getBoundingClientRect().right <= innerWidth,
      ),
    ).toBe(true);
    expect(await sends()).toBe(1);
    const citation = page.getByRole('button', {
      name: 'Transcript 12:00',
      exact: true,
    });
    await expect(citation).toBeVisible();
    await expect(page.locator('.ask-answer').first()).toHaveText('Friday.');
    return {
      friday,
      end,
      monday,
      publish,
      sends,
      labels,
      first,
      original,
      updated,
      citation,
    };
  }

  test.describe(`Live source inspection at ${width}px`, () => {
    test.use({ hasTouch: true });

    for (const target of ['preview', 'jump', 'draft']) {
      test(`a removed citation preserves keyboard position at the ${target}`, async ({
        page,
        browserName,
      }) => {
        const { friday, end, monday, publish, citation, sends } =
          await askBeforeCorrection(page);
        const group = page.getByRole('group', { name: 'Answer sources' });
        const draft = 'What about packing?';
        await input(page).fill(draft);
        await group
          .getByRole('button', { name: 'Show source 12:00' })
          .press('Enter');
        await expect(group.locator('blockquote')).toBeVisible();
        if (target === 'jump') await citation.focus();
        if (target === 'draft') await input(page).focus();

        // The call-side copy survives under a different ID. Its matching
        // words do not make it a valid target for the original citation.
        await publish(
          { ...friday, id: 'call-side', speaker: 'Them' },
          end,
          monday,
        );
        await expect(
          group.getByRole('button', { name: /unavailable/ }),
        ).toBeDisabled();
        await expect(group.locator('blockquote')).toHaveCount(0);
        if (target !== 'draft') {
          await expect(group).toBeFocused();
          await expect(group).toHaveCSS('outline-style', 'solid');
          await page.keyboard.press(
            browserName === 'webkit' && process.platform === 'darwin'
              ? 'Alt+Tab'
              : 'Tab',
          );
        }
        await expect(input(page)).toBeFocused();
        await expect(input(page)).toHaveValue(draft);
        expect(await sends()).toBe(1);
      });
    }

    test('keyboard and touch preserve the draft and hide invalid sources immediately', async ({
      page,
    }) => {
      const { friday, end, monday, publish, sends, citation } =
        await askBeforeCorrection(page);
      const group = page.getByRole('group', { name: 'Answer sources' });
      const show = group.getByRole('button', { name: 'Show source 12:00' });
      const hide = group.getByRole('button', { name: 'Hide source 12:00' });
      const quote = group.locator('blockquote');
      const draft = 'Was Friday changed to Monday?';
      await input(page).fill(draft);
      await expect(quote).toHaveCount(0);
      await show.press('Enter');
      await expect(hide).toBeFocused();
      await expect(hide).toHaveAttribute('aria-expanded', 'true');
      await expect(quote).toHaveText(friday.text);
      await hide.press('Space');
      await expect(show).toBeFocused();
      await expect(quote).toHaveCount(0);
      await show.tap();
      await expect(quote).toHaveText(friday.text);
      await hide.tap();
      await expect(quote).toHaveCount(0);
      const changed = { ...friday, text: 'Delivery is Wednesday.' };
      for (const lines of [
        [changed, end, monday],
        [{ ...friday, atMs: 721000 }, end, monday],
        [friday, changed, end, monday],
        [end, monday],
      ]) {
        await show.tap();
        await expect(quote).toHaveText(friday.text);
        expect(
          await group.evaluate(
            (el) =>
              el.scrollWidth <= el.clientWidth &&
              el.getBoundingClientRect().right <= innerWidth,
          ),
        ).toBe(true);
        await publish(...lines);
        await expect(
          group.getByRole('button', { name: 'Transcript 12:00 · unavailable' }),
        ).toBeDisabled();
        await expect(quote).toHaveCount(0);
        await expect(group.getByRole('button')).toHaveCount(1);
        const markup = await group.innerHTML();
        expect(markup).not.toContain(friday.text);
        expect(markup).not.toContain(changed.text);
        await expect(page.locator('.ask-answer')).toHaveText('Friday.');
        await publish(friday, end, monday);
        await expect(show).toHaveAttribute('aria-expanded', 'false');
        await expect(quote).toHaveCount(0);
      }
      await expect(input(page)).toHaveValue(draft);
      expect(await sends()).toBe(1);
      await show.press('Enter');
      await citation.press('Enter');
      await expect(page.locator('#transcript-line-delivery')).toBeFocused();
      await page.getByRole('tab', { name: 'Ask', exact: true }).click();
      await expect(page.locator('.ask-scope')).toBeVisible();
      await expect(page.locator('.ask-entry')).toHaveCount(0);
      expect(await sends()).toBe(1);
    });

    test('two answers citing one line have independent disclosures that clear on exit', async ({
      page,
    }) => {
      const { sends } = await askBeforeCorrection(page);
      const entries = page.locator('.ask-entry');
      await input(page).fill('What was the original date?');
      await send(page).click();
      await expect(entries).toHaveCount(2);
      await entries
        .first()
        .getByRole('button', { name: 'Show source 12:00' })
        .click();
      await expect(entries.first().locator('blockquote')).toHaveText(
        'Delivery is Friday.',
      );
      await expect(entries.last().locator('blockquote')).toHaveCount(0);
      if (width === 390) {
        await page.getByRole('button', { name: 'Clear conversation' }).click();
        await expect(page.getByText(/Conversation cleared/)).toBeVisible();
      } else {
        await page.evaluate(async () => {
          await window.liveTest.publish({
            status: 'ended',
            endPrompt: undefined,
          });
          await window.liveTest.start();
        });
        await page.getByRole('tab', { name: 'Ask', exact: true }).click();
        await expect(
          page
            .getByText('Waiting for transcript lines', { exact: true })
            .first(),
        ).toBeVisible();
      }
      await expect(entries).toHaveCount(0);
      await expect(page.locator('.meeting-ask blockquote')).toHaveCount(0);
      expect(await sends()).toBe(2);
    });
  });

  test(`Live answers keep their keyboard citation after refresh at ${width}px`, async ({
    page,
  }) => {
    const { citation, sends } = await askBeforeCorrection(page);
    await citation.press('Enter');
    await expect(page.locator('#transcript-line-delivery')).toBeFocused();
    await page.getByRole('tab', { name: 'Ask', exact: true }).click();
    await expect(page.locator('.ask-scope')).toContainText(
      'Uses all 3 available transcript lines',
    );
    await expect(page.locator('.ask-entry')).toHaveCount(0);
    expect(await sends()).toBe(1);
  });

  test(`Live answers keep their own last sent line at ${width}px`, async ({
    page,
  }) => {
    const {
      friday,
      end,
      monday,
      publish,
      sends,
      labels,
      first,
      original,
      updated,
    } = await askBeforeCorrection(page);
    await page.evaluate(() =>
      window.qaTest.answer({
        answer: 'Monday.',
        citations: ['correction'],
        insufficient: false,
      }),
    );
    await input(page).fill('Has that changed?');
    await send(page).click();
    await expect(labels).toHaveText([
      updated,
      'Model answer · Last line sent 12:35',
    ]);
    await input(page).focus();
    await publish(friday, end, { ...monday, atMs: 730000 });
    await expect(first).toHaveText(original);
    await expect(input(page)).toBeFocused();
    await publish(friday, end, monday);
    await expect(first).toHaveText(updated);
    await publish(friday, end, { ...monday, id: end.id });
    await expect(first).toHaveText(original);
    await publish(friday, end, monday);
    await expect(first).toHaveText(updated);
    await publish(friday, end, { ...monday, atMs: end.atMs });
    await expect(first).toHaveText(original);
    await publish(friday, end, monday);
    await expect(first).toHaveText(updated);
    await publish(friday, { ...end, text: 'Packing changed.' }, monday);
    await expect(first).toHaveText(original);
    await publish(friday, end, monday);
    await expect(first).toHaveText(updated);
    await publish(friday, monday, { ...end, id: 'replacement', atMs: 760000 });
    await expect(first).toHaveText(original);
    await expect(labels.last()).toHaveText(
      'Model answer · Last line sent 12:35',
    );
    expect(await sends()).toBe(2);
    if (width === 390) {
      await page.getByRole('button', { name: 'Clear conversation' }).click();
      await expect(page.getByText(/Conversation cleared/)).toBeVisible();
    } else {
      await page.evaluate(async () => {
        await window.liveTest.publish({
          status: 'ended',
          endPrompt: undefined,
        });
        await window.liveTest.start();
      });
      await page.getByRole('tab', { name: 'Ask', exact: true }).click();
      await expect(
        page.getByText('Waiting for transcript lines', { exact: true }).first(),
      ).toBeVisible();
    }
    await expect(labels).toHaveCount(0);
    expect(await sends()).toBe(2);
  });
}

for (const refresh of [false, true]) {
  test(`Before the first live Send, disclose the prepared lines ${refresh ? 'with' : 'without'} refresh`, async ({
    page,
  }) => {
    await page.setViewportSize({ width: 390, height: 844 });
    await open(page);
    const friday = {
      id: 'delivery',
      atMs: 720000,
      speaker: 'Alex',
      text: 'Delivery is Friday.',
    };
    const packing = {
      ...friday,
      id: 'packing',
      atMs: 740000,
      text: 'Packing is ready.',
    };
    const monday = {
      ...friday,
      id: 'correction',
      atMs: 755000,
      text: 'Correction, delivery is Monday.',
    };
    const publish = (...lines: (typeof friday)[]) =>
      page.evaluate(
        (transcript) => window.liveTest.publish({ transcript }),
        lines,
      );
    const calls = (name: string) =>
      page.evaluate(
        (command) =>
          window.qaTest.calls.filter((c) => c.command === command).length,
        name,
      );
    const update = page.getByRole('button', { name: 'Use latest transcript' });
    const description = page.locator('#ask-scope > p');
    await publish(friday, packing);
    await update.click();
    await expect(description).toContainText('Last prepared line 12:20');
    const prepared = await calls('question_scope');
    const draft = 'When is delivery?';
    await input(page).fill(draft);

    for (const lines of [
      [friday, { ...packing, text: 'Packing delayed.' }],
      [packing],
      [packing, friday],
      [friday, packing, { ...monday, id: packing.id }],
      [friday, packing, { ...monday, atMs: packing.atMs }],
      [friday, packing, { ...monday, atMs: 730000 }],
    ]) {
      await publish(...lines);
      await expect(description).toContainText('Prepared 2 transcript lines');
      await expect(description).toContainText(
        'Last prepared line 12:20. The visible transcript may differ.',
      );
      await expect(description).not.toContainText(/Uses all|Newer lines/);
      await publish(friday, packing);
      await expect(description).toContainText(
        'Uses all 2 available transcript lines',
      );
    }
    await publish(friday, packing, monday);
    await expect(send(page)).toHaveAccessibleDescription(
      /Prepared 2 transcript lines.*Last prepared line 12:20.*Newer lines are excluded.*Use latest transcript/,
    );
    await expect(input(page)).toBeFocused();
    await expect(input(page)).toHaveValue(draft);
    await expect(page.locator('.ask-entry')).toHaveCount(0);
    expect(await calls('question_scope')).toBe(prepared);
    expect(
      await description.evaluate(
        (el) =>
          el.scrollWidth <= el.clientWidth &&
          el.getBoundingClientRect().right <= innerWidth,
      ),
    ).toBe(true);
    if (refresh) {
      await update.click();
      await expect(send(page)).toHaveAccessibleDescription(
        /Uses all 3 available transcript lines.*Last prepared line 12:35/,
      );
      await expect(description).not.toContainText('Newer lines are excluded');
    }
    await expect(input(page)).toHaveValue(draft);
    expect(await calls('ask_question')).toBe(0);
    await page.evaluate(
      (updated) =>
        window.qaTest.answer({
          answer: updated ? 'Monday.' : 'Friday.',
          insufficient: false,
          citations: [updated ? 'correction' : 'delivery'],
        }),
      refresh,
    );
    await send(page).press('Enter');
    await expect(page.locator('.ask-answer-label')).toContainText(
      refresh
        ? 'Last line sent 12:35'
        : 'Last line sent 12:20 · Newer lines available',
    );
    expect(await calls('ask_question')).toBe(1);
  });
}

async function pendingCancel(page: Page) {
  await open(page);
  await input(page).fill('Which day?');
  await send(page).click();
  await expect(page.locator('#ask-scope')).toContainText('1 prior exchange');
  await page.evaluate(() => {
    window.qaTest.hold();
    window.qaTest.holdCancel();
  });
  await input(page).fill('Which greenhouse?');
  await send(page).click();
  await page.getByRole('button', { name: 'Cancel answer' }).press('Enter');
}

function sentTickets(page: Page) {
  return page.evaluate(() =>
    window.qaTest.calls
      .filter((call) => call.command === 'ask_question')
      .map((call) => (call.args as { ticket: string }).ticket),
  );
}

function scopeCount(page: Page) {
  return page.evaluate(
    () =>
      window.qaTest.calls.filter((c) => c.command === 'question_scope').length,
  );
}

test('held shortcut cannot send when cancellation restores the scope', async ({
  page,
}) => {
  await pendingCancel(page);
  await input(page).fill('Which greenhouse gate?');
  await expect(send(page)).toBeDisabled();
  await expect(input(page)).toBeFocused();
  await page.keyboard.down('Control');
  await page.keyboard.down('Enter');
  expect(await sentTickets(page)).toHaveLength(2);

  await page.evaluate(() => window.qaTest.finishCancel());
  await expect(send(page)).toBeEnabled();
  await expect(input(page)).toBeFocused();
  await page.keyboard.down('Enter');
  await page.keyboard.up('Enter');
  expect(await sentTickets(page)).toHaveLength(2);
  await expect(input(page)).toHaveValue('Which greenhouse gate?');
  await expect(input(page)).toBeFocused();

  await page.keyboard.press('Enter');
  await page.keyboard.up('Control');
  await expect(page.locator('.ask-entry h3').last()).toHaveText(
    'Which greenhouse gate?',
  );
  expect(await sentTickets(page)).toHaveLength(3);
});

test('held Enter cannot retry a failed question when Send regains focus', async ({
  page,
}) => {
  await open(page);
  await page.evaluate(() => window.qaTest.fail('Offline.'));
  await input(page).fill('Which day?');
  await send(page).focus();
  await expect(send(page)).toBeFocused();
  await page.keyboard.down('Enter');
  await expect(
    page.getByRole('alert').filter({ hasText: 'Offline.' }),
  ).toBeFocused();
  expect(await sentTickets(page)).toHaveLength(1);

  await send(page).focus();
  await expect(send(page)).toBeFocused();
  await page.keyboard.down('Enter');
  await page.keyboard.up('Enter');
  expect(await sentTickets(page)).toHaveLength(1);
  await expect(input(page)).toHaveValue('Which day?');
  await expect(send(page)).toBeFocused();

  await page.keyboard.press('Enter');
  await expect(page.locator('.ask-entry h3')).toHaveText('Which day?');
  expect(await sentTickets(page)).toHaveLength(2);
});

test('a cancellation error receives focus as soon as its alert appears', async ({
  page,
}) => {
  await pendingCancel(page);
  await input(page).focus();
  // Check the first render, before another frame or a keyboard action
  // can hide a missed focus change.
  const focused = await page.evaluate(
    () =>
      new Promise<boolean>((resolve) => {
        const observer = new MutationObserver(() => {
          const alert = document.querySelector('.ask-error[role="alert"]');
          if (!alert) return;
          observer.disconnect();
          resolve(document.activeElement === alert);
        });
        observer.observe(document.body, { childList: true, subtree: true });
        window.qaTest.finishCancel('Cancellation unavailable.');
      }),
  );
  expect(focused).toBe(true);
  await expect(input(page)).toHaveValue('Which greenhouse?');
});

for (const error of ['', 'Cancellation unavailable.']) {
  const outcome = error ? 'failure' : 'success';
  test(`delayed Cancel answer ${outcome} requires a fresh ticket and explicit retry`, async ({
    page,
  }) => {
    await pendingCancel(page);
    await expect(input(page)).toHaveValue('Which greenhouse?');
    expect.soft(await send(page).isDisabled()).toBe(true);
    await input(page).fill('Which greenhouse gate?');
    await input(page).press('Control+Enter');
    expect(await sentTickets(page)).toHaveLength(2);
    await page.evaluate((error) => window.qaTest.finishCancel(error), error);
    if (error) {
      await expect(
        page.getByRole('alert').filter({ hasText: error }),
      ).toBeFocused();
    } else {
      await expect(page.getByText(/Stopped waiting/)).toBeVisible();
      await expect(input(page)).toBeFocused();
    }
    await expect(input(page)).toHaveValue('Which greenhouse gate?');
    await expect(page.locator('#ask-scope')).toContainText('1 prior exchange');
    await input(page).press('Control+Enter');
    await expect(page.locator('.ask-entry h3')).toHaveText([
      'Which day?',
      'Which greenhouse gate?',
    ]);
    expect(new Set(await sentTickets(page)).size).toBe(3);
  });

  test(`Stop supersedes delayed Cancel answer ${outcome}`, async ({ page }) => {
    await pendingCancel(page);
    const stoppedCount = (await scopeCount(page)) + 1;
    await page.evaluate(() => window.liveTest.publish({ status: 'ended' }));
    await expect.poll(() => scopeCount(page)).toBe(stoppedCount);
    await expect(send(page)).toBeEnabled();
    const view = page.getByRole('button', {
      name: 'View transcript',
      exact: true,
    });
    await view.focus();
    await settleCancel(page, error);
    expect.soft(await scopeCount(page)).toBe(stoppedCount);
    await expect(page.getByText(error || /Stopped waiting/)).toHaveCount(0);
    await expect(view).toBeFocused();
    await expect(input(page)).toHaveValue('Which greenhouse?');
    await expect(page.locator('.ask-entry h3')).toHaveText(['Which day?']);
    expect(await sentTickets(page)).toHaveLength(2);
  });
}

async function settleCancel(page: Page, error?: string) {
  await page.evaluate(async (error) => {
    window.qaTest.finishCancel(error);
    // Let the reply render and any deferred focus run.
    await new Promise(requestAnimationFrame);
    await new Promise(requestAnimationFrame);
  }, error);
}

test('clearing history supersedes delayed Cancel answer success', async ({
  page,
}) => {
  await pendingCancel(page);
  await page.getByRole('button', { name: 'Clear conversation' }).click();
  const cleared = page.getByText(/Conversation cleared/);
  await expect(cleared).toBeVisible();
  const count = await scopeCount(page);
  await settleCancel(page);
  expect(await scopeCount(page)).toBe(count);
  await expect(cleared).toBeVisible();
  await expect(page.locator('.ask-entry')).toHaveCount(0);
  await expect(page.locator('#ask-scope')).toContainText('0 prior exchanges');
});

for (const change of ['reopening Ask', 'starting a new session']) {
  test(`${change} supersedes delayed Cancel answer failure`, async ({
    page,
  }) => {
    await pendingCancel(page);
    if (change === 'reopening Ask') {
      await page.getByRole('button', { name: 'View transcript' }).click();
    } else {
      await page.evaluate(async () => {
        await window.liveTest.publish({ status: 'ended' });
        await window.liveTest.publish({
          status: 'running',
          transcript: [
            {
              id: 'orchard',
              atMs: 0,
              speaker: 'Sam',
              text: 'The orchard opens on Sunday.',
            },
          ],
        });
      });
    }
    await page.getByRole('tab', { name: 'Ask', exact: true }).click();
    await expect(page.locator('#ask-scope')).toContainText('0 prior exchanges');
    await expect(input(page)).toHaveValue('');
    await input(page).fill('When do we open?');
    const count = await scopeCount(page);
    await settleCancel(page, 'Cancellation unavailable.');
    expect(await scopeCount(page)).toBe(count);
    await expect(page.getByText('Cancellation unavailable.')).toHaveCount(0);
    await expect(input(page)).toHaveValue('When do we open?');
    await expect(page.locator('.ask-entry')).toHaveCount(0);
  });
}

for (const via of ['shortcut', 'Send button']) {
  test(`pending Ask from the ${via} keeps Cancel one tab away`, async ({
    page,
    browserName,
  }) => {
    await open(page);
    await page.evaluate(() => window.qaTest.hold());
    await input(page).fill('Which day?');
    await expect(send(page)).toBeEnabled();
    const tab =
      browserName === 'webkit' && process.platform === 'darwin'
        ? 'Alt+Tab'
        : 'Tab';
    if (via === 'Send button') {
      await page.keyboard.press(tab);
      await expect(send(page)).toBeFocused();
      await page.keyboard.press('Enter');
    } else {
      await page.keyboard.press('Control+Enter');
    }
    const cancel = page.getByRole('button', { name: 'Cancel answer' });
    await expect(cancel).toBeVisible();
    await expect(input(page)).toBeFocused();
    await expect(input(page)).not.toBeEditable();
    await page.keyboard.type('x');
    await expect(input(page)).toHaveValue('Which day?');
    await page.keyboard.press(tab);
    await expect(cancel).toBeFocused();

    if (via === 'Send button') {
      await page.evaluate(() => window.qaTest.release());
      await expect(page.locator('.ask-entry h3')).toHaveText('Which day?');
      await expect(input(page)).toHaveValue('');
    } else {
      await page.keyboard.press('Enter');
      await expect(page.getByText(/Stopped waiting/)).toBeVisible();
      await expect(input(page)).toHaveValue('Which day?');
    }
    await expect(input(page)).toBeEditable();
    await expect(input(page)).toBeFocused();
    expect(await sentTickets(page)).toHaveLength(1);
  });
}

test('refreshing Ask keeps a keyboard draft usable through a failed scope and retry', async ({
  page,
}) => {
  await open(page);
  const question = input(page);
  const update = page.getByRole('button', { name: 'Use latest transcript' });
  const retry = page.getByRole('button', { name: 'Try again', exact: true });
  await question.fill('Which day?');
  await expect(send(page)).toBeEnabled();
  await page.evaluate(() =>
    window.qaTest.scopeError('Transcript unavailable.'),
  );
  await update.press('Enter');
  await expect(page.getByRole('alert')).toBeFocused();
  await page.evaluate(() => {
    window.qaTest.scopeError('');
    window.qaTest.holdScope();
  });
  await retry.press('Enter');
  await expect(question).toBeFocused();
  await expect(send(page)).toBeDisabled();
  await page.keyboard.type(' And where?');
  await page.evaluate(() => window.qaTest.releaseScope());
  await expect(send(page)).toBeEnabled();
  await expect(question).toBeFocused();
  await expect(question).toHaveValue('Which day? And where?');
  expect(await sentTickets(page)).toHaveLength(0);
});

for (const outcome of ['success', 'failure']) {
  test(`refreshing Ask leaves focus on View transcript after a delayed ${outcome}`, async ({
    page,
    browserName,
  }) => {
    await open(page);
    await input(page).fill('Where?');
    await expect(send(page)).toBeEnabled();
    await page.evaluate(() => window.qaTest.holdScope());
    await page
      .getByRole('button', { name: 'Use latest transcript' })
      .press('Enter');
    await expect(input(page)).toBeFocused();
    await page.keyboard.press(
      browserName === 'webkit' && process.platform === 'darwin'
        ? 'Alt+Shift+Tab'
        : 'Shift+Tab',
    );
    const view = page.getByRole('button', {
      name: 'View transcript',
      exact: true,
    });
    await expect(view).toBeFocused();
    if (outcome === 'failure') {
      await page.evaluate(() =>
        window.qaTest.releaseScope('Transcript unavailable.'),
      );
      await expect(page.getByRole('alert')).toContainText(
        'Transcript unavailable.',
      );
    } else {
      await page.evaluate(() => window.qaTest.releaseScope());
      await expect(send(page)).toBeEnabled();
    }
    await expect(view).toBeFocused();
    expect(await sentTickets(page)).toHaveLength(0);
  });
}

for (const target of ['Cancel answer', 'View transcript']) {
  test(`Stop during a pending Ask preserves keyboard focus from ${target}`, async ({
    page,
    browserName,
  }) => {
    await open(page);
    await page.evaluate(() => window.qaTest.hold());
    const question = input(page);
    await question.fill('Which day?');
    await expect(send(page)).toBeEnabled();
    await page.keyboard.press('Control+Enter');
    await expect(question).not.toBeEditable();
    await expect(
      page
        .getByRole('status')
        .filter({ hasText: 'Waiting for a model answer' }),
    ).toHaveCount(1);
    const forward = target === 'Cancel answer';
    const tab = forward ? 'Tab' : 'Shift+Tab';
    await page.keyboard.press(
      browserName === 'webkit' && process.platform === 'darwin'
        ? 'Alt+' + tab
        : tab,
    );
    const focused = page.getByRole('button', { name: target, exact: true });
    await expect(focused).toBeFocused();
    await page.evaluate(() => window.liveTest.publish({ status: 'ended' }));
    await expect(send(page)).toBeEnabled();
    await expect(question).toBeEditable();
    await expect(question).toHaveValue('Which day?');
    await expect(forward ? question : focused).toBeFocused();
    await expect(page.getByText(/Waiting for a model answer/)).toHaveCount(0);
    await expect(
      page
        .getByRole('status')
        .filter({ hasText: 'Meeting ended. Ask stopped waiting.' }),
    ).toBeVisible();
    await expect(page.locator('.ask-entry')).toHaveCount(0);
    expect(await sentTickets(page)).toHaveLength(1);
    if (forward) {
      await page.keyboard.press('Control+Enter');
      await expect(page.locator('.ask-entry h3')).toHaveText('Which day?');
      expect(new Set(await sentTickets(page)).size).toBe(2);
    }
  });
}

test('a pending Ask reply leaves focus on the control the person moved to', async ({
  page,
  browserName,
}) => {
  await open(page);
  await page.evaluate(() => window.qaTest.hold());
  await input(page).fill('Which day?');
  await expect(send(page)).toBeEnabled();
  await page.keyboard.press('Control+Enter');
  await expect(
    page.getByRole('button', { name: 'Cancel answer' }),
  ).toBeVisible();
  const view = page.getByRole('button', {
    name: 'View transcript',
    exact: true,
  });
  await page.keyboard.press(
    browserName === 'webkit' && process.platform === 'darwin'
      ? 'Alt+Shift+Tab'
      : 'Shift+Tab',
  );
  await expect(view).toBeFocused();
  await page.evaluate(() => window.qaTest.release());
  await expect(page.locator('.ask-entry h3')).toHaveText('Which day?');
  await expect(view).toBeFocused();
  await page.keyboard.press('Enter');
  await expect(page.getByRole('tab', { name: /Transcript/ })).toHaveAttribute(
    'aria-selected',
    'true',
  );
  expect(await sentTickets(page)).toHaveLength(1);
});

test('a delayed cancellation lets the person move on before it finishes', async ({
  page,
}) => {
  await pendingCancel(page);
  await expect(input(page)).toBeFocused();
  await expect(input(page)).toBeEditable();
  const view = page.getByRole('button', {
    name: 'View transcript',
    exact: true,
  });
  await view.focus();
  await settleCancel(page);
  await expect(page.getByText(/Stopped waiting/)).toBeVisible();
  await expect(view).toBeFocused();
});

for (const action of ['answer', 'cancellation'] as const) {
  test(`a delayed ${action} failure leaves the keyboard on View transcript`, async ({
    page,
  }) => {
    if (action === 'answer') {
      await open(page);
      await page.evaluate(() => window.qaTest.hold());
      await input(page).fill('Which greenhouse?');
      await expect(send(page)).toBeEnabled();
      await page.keyboard.press('Control+Enter');
      await expect(
        page.getByRole('button', { name: 'Cancel answer' }),
      ).toBeVisible();
    } else {
      await pendingCancel(page);
    }
    await expect(input(page)).toBeFocused();
    const view = page.getByRole('button', {
      name: 'View transcript',
      exact: true,
    });
    await view.focus();
    await expect(view).toBeFocused();
    await page.evaluate((action) => {
      if (action === 'answer') {
        window.qaTest.fail('Answer unavailable.');
        window.qaTest.release();
      } else {
        window.qaTest.finishCancel('Cancellation unavailable.');
      }
    }, action);
    await expect(
      page.getByRole('alert').filter({ hasText: /unavailable/ }),
    ).toBeVisible();
    await expect(input(page)).toHaveValue('Which greenhouse?');
    await expect(view).toBeFocused();
    await page.keyboard.press('Enter');
    await expect(page.getByRole('tab', { name: /Transcript/ })).toHaveAttribute(
      'aria-selected',
      'true',
    );
    expect(await sentTickets(page)).toHaveLength(action === 'answer' ? 1 : 2);
  });
}

test('a failed answer moves focus from the disappearing Cancel button to the alert', async ({
  page,
}) => {
  await open(page);
  await page.evaluate(() => window.qaTest.hold());
  await input(page).fill('Which greenhouse?');
  await send(page).click();
  const cancel = page.getByRole('button', { name: 'Cancel answer' });
  await cancel.focus();
  await expect(cancel).toBeFocused();
  await page.evaluate(() => {
    window.qaTest.fail('Answer unavailable.');
    window.qaTest.release();
  });
  await expect(
    page.getByRole('alert').filter({ hasText: 'Answer unavailable.' }),
  ).toBeFocused();
  await expect(input(page)).toBeEditable();
  await expect(input(page)).toHaveValue('Which greenhouse?');
  expect(await sentTickets(page)).toHaveLength(1);
});

for (const timing of ['before', 'after']) {
  test(`leaving through a citation closes Ask when the next scope arrives ${timing} reopening`, async ({
    page,
  }) => {
    await open(page);
    await input(page).fill('What did we decide?');
    await expect(send(page)).toBeEnabled();
    await page.evaluate(() => window.qaTest.holdScope());
    await send(page).click();
    await page
      .getByRole('button', { name: 'Transcript 0:01', exact: true })
      .press('Enter');
    await expect(page.locator('#transcript-line-qa-1')).toBeFocused();
    const release = () =>
      page.evaluate(async () => {
        window.qaTest.releaseScope();
        await new Promise(requestAnimationFrame);
        await new Promise(requestAnimationFrame);
      });
    if (timing === 'before') await release();
    await page.getByRole('button', { name: 'Back to Ask' }).press('Enter');
    await expect(input(page)).toBeFocused();
    if (timing === 'after') await release();
    await expect(page.locator('#ask-scope')).toContainText(
      '0 prior exchanges',
      { timeout: 2000 },
    );
    await expect(page.locator('.ask-entry')).toHaveCount(0);
    await input(page).fill('Which day?');
    await send(page).click();
    await expect(page.locator('.ask-entry h3')).toHaveText(['Which day?']);
    await expect(page.locator('#ask-scope')).toContainText('1 prior exchange');
  });
}
