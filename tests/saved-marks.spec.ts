import AxeBuilder from '@axe-core/playwright';
import { expect, test, type Page } from '@playwright/test';
import { audioCoversMs } from '../src/lib/transcriptTurns';
import { doubleClickInPlace, holdKey } from './fixtures/held-keys';
import type {} from './fixtures/native-microphone';
import type {} from './fixtures/native-meeting-history';

// Fictional meeting; the audio is the synthetic tone.
const title = 'Fictional nursery planning';
const filler = (count: number, from: number) =>
  Array.from({ length: count }, (_, index) => ({
    atMs: from + index * 8_000,
    label: 'them',
    speakerId: index % 2,
    text: `Fictional remark ${index + 1} about the seed trays on the bench.`,
  }));
const fee = 'The delivery fee goes up in March.';
const friday = 'Can we move the planting day to Friday?';
const long =
  'If the frost holds past the second week we should keep the young trees under cover, order another roll of fleece, and ask the co-op whether they can hold our delivery until the ground is soft enough to dig.';
const transcript = [
  { atMs: 1_000, label: 'them', speakerId: 0, text: fee, marked: true },
  ...filler(20, 60_000),
  { atMs: 698_000, label: 'you', text: friday, marked: true },
  {
    atMs: 699_000,
    label: 'you',
    text: 'A likely echo.',
    echo: true,
    marked: true,
  },
  { atMs: 1_292_000, label: 'them', speakerId: 1, text: long, marked: true },
  ...filler(8, 1_300_000),
];
const parts = [
  {
    part: 0,
    offsetMs: 0,
    tracks: [{ track: 'microphone', durationMs: 600_000 }],
  },
  {
    part: 1,
    offsetMs: 1_290_000,
    tracks: [{ track: 'microphone', durationMs: 60_000 }],
  },
];

async function open(
  page: Page,
  { audio = true, lines = transcript, recorded = parts } = {},
) {
  await page.addInitScript(
    ({ title, lines, parts }) => {
      const win = window as unknown as Record<string, unknown>;
      win.standInAutoPriorContext = false;
      win.standInMeetings = [
        {
          title,
          startedAtMs: Date.UTC(2026, 4, 15, 14),
          durationMs: 1_925_000,
          sources: 'both',
          notes: 'Bring gloves.',
          meetingNotes: '## Decisions\n\n- Order fleece.',
          speakerNames: { 0: 'Robin', 1: 'Sasha' },
          transcript: lines,
          cues: [],
        },
      ];
      if (parts) win.standInAudio = { [title]: parts };
    },
    { title, lines, parts: audio ? recorded : null },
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
  await reopen(page);
}

const reopen = (page: Page) =>
  page
    .getByRole('list', { name: 'Meetings' })
    .getByRole('button', { name: new RegExp('^' + title) })
    .click();
const section = (page: Page) => page.getByRole('region', { name: /^Marks \(/ });
const remove = (page: Page, time: string) =>
  section(page).getByRole('button', { name: `Remove mark at ${time}` });
const play = (page: Page, time: string) =>
  section(page).getByRole('button', { name: `Play from ${time}` });
const undo = (page: Page) =>
  section(page).getByRole('button', { name: 'Undo' });
/** Waits out the half second in which a press in one place, or of one key,
 * is one press. */
const pause = (page: Page) => page.waitForTimeout(650);
const marked = (page: Page) =>
  page.evaluate(() =>
    window.historyTest
      .meetings()[0]
      .transcript.flatMap((line) =>
        line.marked && !line.echo ? [line.atMs] : [],
      ),
  );
const fits = (page: Page) =>
  page.evaluate(
    () => document.documentElement.scrollWidth <= window.innerWidth,
  );

test('audio covers a moment only inside the part the player would use', () => {
  const at = (ms: number) => audioCoversMs(parts, ms);
  expect([0, 599_999, 1_290_000, 1_349_999].map(at)).toEqual(
    Array(4).fill(true),
  );
  expect([600_000, 1_289_999, 1_350_000].map(at)).toEqual(Array(3).fill(false));
  expect(audioCoversMs([], 0)).toBe(false);
  // The player starts at the later part here, and that one is over.
  const overlapping = [
    { offsetMs: 0, tracks: [{ durationMs: 9_000 }] },
    { offsetMs: 1_000, tracks: [{ durationMs: 0 }] },
  ];
  expect(audioCoversMs(overlapping, 5_000)).toBe(false);
});

for (const width of [390, 1440]) {
  test(`marks list each line and jump to it at ${width}px`, async ({
    page,
  }) => {
    await page.setViewportSize({ width, height: 900 });
    await open(page);
    const marks = section(page);
    await expect(marks.getByRole('heading')).toHaveText('Marks (3)');
    await expect(marks.getByRole('listitem')).toHaveText([
      `0:01Robin ${fee}Keep as commitment`,
      `11:38You ${friday}Keep as commitment`,
      `21:32Sasha ${long}Keep as commitment`,
    ]);
    // After Audio, before Transcript.
    const headings = await page.locator('.history h2').allTextContents();
    const at = headings.indexOf('Marks (3)');
    expect(headings[at - 1]).toBe('Audio');
    expect(headings[at + 1]).toMatch(/^Transcript/);
    // Nobody recorded the second moment.
    await expect(play(page, '0:01')).toBeVisible();
    await expect(play(page, '11:38')).toHaveCount(0);
    await expect(play(page, '21:32')).toBeVisible();
    // A long line takes two lines here, and is whole in the transcript.
    // Times stay in one column, with or without Play.
    const lefts = await marks
      .locator('time')
      .evaluateAll((all) => all.map((time) => time.getBoundingClientRect().x));
    expect(new Set(lefts).size).toBe(1);
    const height = await marks
      .getByRole('button', { name: /Sasha/ })
      .evaluate((button) => button.getBoundingClientRect().height);
    expect(height).toBeLessThan(72);
    expect(await fits(page)).toBe(true);
    const axe = await new AxeBuilder({ page })
      .include('.saved-marks')
      .analyze();
    expect(axe.violations).toEqual([]);

    // Filters would hide the line; a jump clears them.
    await page.getByRole('searchbox', { name: 'Find in transcript' }).fill('x');
    await marks.getByRole('button', { name: /Friday/ }).press('Enter');
    const line = page.locator('.transcript-line', { hasText: friday });
    await expect(line).toBeFocused();
    await expect(line).toBeInViewport({ ratio: 0.95 });
  });
}

test('a mark can be removed and brought back from the keyboard', async ({
  page,
}) => {
  await open(page);
  await remove(page, '11:38').press('Enter');
  await expect(undo(page)).toBeFocused();
  await expect(undo(page)).toHaveAccessibleDescription(
    'Mark at 11:38 removed.',
  );
  await expect(section(page).getByRole('status')).toHaveText(
    'Mark at 11:38 removed. Undo',
  );
  await expect(section(page).getByRole('heading')).toHaveText('Marks (2)');
  expect(await marked(page)).toEqual([1_000, 1_292_000]);

  await pause(page);
  await page.keyboard.press('Enter');
  const line = section(page).getByRole('button', { name: /Friday/ });
  await expect(line).toBeFocused();
  await expect(section(page).getByRole('heading')).toHaveText('Marks (3)');
  await expect(undo(page)).toHaveCount(0);
  expect(await marked(page)).toEqual([1_000, 698_000, 1_292_000]);
});

test('Undo is for the last mark removed and ends when the meeting is left', async ({
  page,
}) => {
  await open(page, {
    lines: transcript.filter((line) => line.text !== long),
  });
  await remove(page, '11:38').click();
  await expect(section(page).getByRole('heading')).toHaveText('Marks (1)');
  await pause(page);
  await remove(page, '0:01').click();
  // The last mark is gone, but it can still be brought back.
  await expect(section(page).getByRole('heading')).toHaveText('Marks (0)');
  await expect(section(page).getByRole('status')).toContainText('0:01');
  await pause(page);
  await undo(page).click();
  await expect(section(page).getByRole('listitem')).toHaveCount(1);
  await pause(page);
  await remove(page, '0:01').click();
  await expect(undo(page)).toBeFocused();

  await page.getByRole('button', { name: 'Back to meetings' }).click();
  await reopen(page);
  await expect(
    page.getByRole('heading', { name: /^Transcript/ }),
  ).toBeVisible();
  await expect(section(page)).toHaveCount(0);
});

test('a meeting without marks or audio shows neither the section nor Play', async ({
  page,
}) => {
  await open(page, { audio: false });
  await expect(section(page).getByRole('listitem')).toHaveCount(3);
  await expect(
    section(page).getByRole('button', { name: /^Play/ }),
  ).toHaveCount(0);
});

test('Play starts at the mark, carries on, and can be paused there', async ({
  page,
}) => {
  await open(page);
  await play(page, '0:01').click();
  const pause = section(page).getByRole('button', { name: 'Pause 0:01' });
  await expect(pause).toBeVisible();
  await expect
    .poll(async () => Number(await position(page).inputValue()))
    .toBeGreaterThanOrEqual(1_000);
  await expect(page.locator('.transcript-segment.is-playing')).toContainText(
    fee,
  );
  await pause.click();
  await expect(play(page, '0:01')).toBeVisible();
  // The other recorded part.
  await play(page, '21:32').click();
  await expect(
    section(page).getByRole('button', { name: 'Pause 21:32' }),
  ).toBeVisible();
  await expect(position(page)).toHaveValue(/^129\d000$/);
});

const position = (page: Page) => page.getByRole('slider', { name: 'Position' });
const track = (page: Page) => page.getByRole('combobox', { name: 'Track' });
const alerts = (page: Page) =>
  page.getByRole('region', { name: 'Audio' }).getByRole('alert');
/** The microphone stopped early; the call and a later part go on. */
const uneven = {
  lines: [
    {
      atMs: 3_000,
      label: 'them',
      speakerId: 0,
      text: fee,
      marked: true,
    },
    ...filler(2, 1_300_000),
  ],
  recorded: [
    {
      part: 0,
      offsetMs: 0,
      // The first one asked for is the one that can be made to fail.
      tracks: [
        { track: 'call', durationMs: 4_000 },
        { track: 'microphone', durationMs: 1_000 },
      ],
    },
    {
      part: 1,
      offsetMs: 1_290_000,
      tracks: [
        { track: 'call', durationMs: 60_000 },
        { track: 'microphone', durationMs: 60_000 },
      ],
    },
  ],
};
/** Stopped where the mark is, for longer than a jump takes to start. */
async function staysAtMark(page: Page) {
  await expect(alerts(page)).toBeInViewport();
  await page.waitForTimeout(500);
  await expect(position(page)).toHaveValue('3000');
  await expect(play(page, '0:03')).toBeVisible();
}

test('Play never jumps to another part when the chosen track has no audio at the mark', async ({
  page,
}) => {
  await open(page, uneven);
  await track(page).selectOption('microphone');
  await play(page, '0:03').click();
  await expect(alerts(page)).toHaveText(
    'Microphone has no audio at 0:03. Choose another track.',
  );
  await staysAtMark(page);

  // The other track has it, and plays on into the next part.
  await track(page).selectOption('call');
  await expect(alerts(page)).toHaveCount(0);
  await play(page, '0:03').click();
  await expect(
    section(page).getByRole('button', { name: 'Pause 0:03' }),
  ).toBeVisible();
  await expect
    .poll(async () => Number(await position(page).inputValue()))
    .toBeGreaterThanOrEqual(1_290_000);
  await expect(alerts(page)).toHaveCount(0);
});

test('changing Track while a mark plays does not jump to another part', async ({
  page,
}) => {
  await open(page, {
    ...uneven,
    recorded: uneven.recorded.map((part) => ({
      ...part,
      tracks: part.tracks.map((track) =>
        track.durationMs === 4_000 ? { ...track, durationMs: 60_000 } : track,
      ),
    })),
  });
  await track(page).selectOption('call');
  await play(page, '0:03').click();
  await expect(
    section(page).getByRole('button', { name: 'Pause 0:03' }),
  ).toBeVisible();
  await track(page).selectOption('microphone');
  await expect(alerts(page)).toHaveText(
    /^Microphone has no audio at 0:0[345]\. Choose another track\.$/,
  );
  await page.waitForTimeout(500);
  expect(Number(await position(page).inputValue())).toBeLessThan(10_000);
});

test('Play stops at the mark when the only track that reaches it cannot be read', async ({
  page,
}) => {
  await open(page, uneven);
  await expect(track(page)).toHaveValue('both');
  await page.evaluate(() => window.historyTest.failNext('Unreadable track.'));
  await play(page, '0:03').click();
  await expect(alerts(page)).toHaveText(
    'Call audio could not be decoded. No audio can be played at 0:03.',
  );
  await staysAtMark(page);
});

test('Undo ends when the lines of the meeting changed', async ({ page }) => {
  await open(page);
  await remove(page, '11:38').click();
  await expect(undo(page)).toBeFocused();
  await page.evaluate(() => window.historyTest.dropFirstLine());
  // Refused, and the page then reads what is saved now.
  await remove(page, '21:32').click();
  await expect(section(page).getByRole('alert')).toBeVisible();
  await expect(undo(page)).toHaveCount(0);
  await expect(section(page).getByRole('listitem')).toHaveCount(1);
  expect(await marked(page)).toEqual([1_292_000]);
});

test('a second press while a removal is on its way does nothing', async ({
  page,
}) => {
  await open(page);
  await page.evaluate(() => window.historyTest.holdNextEdit());
  const button = remove(page, '0:01');
  await button.click();
  await expect(button).toHaveAttribute('aria-disabled', 'true');
  await button.click({ force: true });
  await remove(page, '11:38').click({ force: true });
  // Counted here: the stand-in records a held call again when released.
  const sent = await page.evaluate(
    () =>
      window.historyTest.calls.filter(
        ({ command }) => command === 'set_kept_line_mark',
      ).length,
  );
  await page.evaluate(() => window.historyTest.releaseEdit());
  await expect(undo(page)).toBeFocused();
  await expect(section(page).getByRole('status')).toContainText('0:01');
  expect(await marked(page)).toEqual([698_000, 1_292_000]);
  expect(sent).toBe(1);
});

test('a removal the meeting refuses keeps the mark, and works when tried again', async ({
  page,
}) => {
  await open(page);
  // As another window would: this page is not told.
  await page.evaluate(() => window.historyTest.editNotes('Changed elsewhere.'));
  await remove(page, '0:01').click();
  const alert = section(page).getByRole('alert');
  await expect(alert).toHaveText(
    'This meeting changed, so its marks were left as they are. Try again.',
  );
  await expect(section(page).getByRole('listitem')).toHaveCount(3);
  await expect(undo(page)).toHaveCount(0);
  expect(await marked(page)).toHaveLength(3);

  await remove(page, '0:01').click();
  await expect(alert).toHaveCount(0);
  await expect(undo(page)).toBeFocused();
  expect(await marked(page)).toEqual([698_000, 1_292_000]);
});

test('a removal that cannot be written says so and can be tried again', async ({
  page,
}) => {
  await open(page);
  const message = 'The meeting could not be saved. Nothing was changed.';
  await page.evaluate((text) => window.historyTest.failNext(text), message);
  await remove(page, '0:01').click();
  await expect(section(page).getByRole('alert')).toHaveText(message);
  await expect(section(page).getByRole('listitem')).toHaveCount(3);
  await remove(page, '0:01').click();
  await expect(section(page).getByRole('listitem')).toHaveCount(2);
});

test('Undo still knows its line after the meeting was renamed', async ({
  page,
}) => {
  await open(page);
  await remove(page, '0:01').click();
  await expect(undo(page)).toBeFocused();
  // Raises the revision, and leaves the lines as they were.
  await page.getByRole('button', { name: 'Rename', exact: true }).click();
  await page
    .getByRole('textbox', { name: 'Meeting title', exact: true })
    .fill(title + ' again');
  await page.getByRole('button', { name: 'Save title', exact: true }).click();
  await expect(page.getByRole('heading', { level: 1 })).toHaveText(
    title + ' again',
  );
  await expect(section(page).getByRole('listitem')).toHaveCount(2);
  await undo(page).click();
  await expect(section(page).getByRole('listitem')).toHaveCount(3);
  expect(await marked(page)).toHaveLength(3);
});

test('a read that began before a removal does not bring the mark back', async ({
  page,
}) => {
  await open(page);
  // The notes are saved, but the copy read after that is still on its way.
  await page.getByRole('button', { name: 'Edit meeting notes' }).click();
  await page
    .getByRole('textbox', { name: 'Meeting notes' })
    .fill('- Order more fleece.');
  await page.evaluate(() => window.historyTest.holdNextOpen());
  await page.getByRole('button', { name: 'Save edit' }).click();
  await expect
    .poll(() => page.evaluate(() => window.historyTest.openHeld()))
    .toBe(true);
  // The page is still at the earlier revision, so the first try is refused.
  await remove(page, '0:01').click();
  await expect(section(page).getByRole('alert')).toBeVisible();
  await remove(page, '0:01').click();
  await expect(undo(page)).toBeFocused();
  await page.evaluate(() => window.historyTest.releaseOpen());
  await expect(page.getByText('Meeting notes saved locally.')).toBeVisible();
  await expect(section(page).getByRole('listitem')).toHaveCount(2);
  expect(await marked(page)).toHaveLength(2);
});

test('a search result still opens after a removal', async ({ page }) => {
  await open(page);
  await page.getByRole('button', { name: 'Back to meetings' }).click();
  await page.getByRole('searchbox', { name: 'Search meetings' }).fill('fleece');
  const hit = page
    .getByRole('list', { name: `Found in ${title}` })
    .getByRole('button', { name: /^Transcript/ });
  await hit.click();
  await remove(page, '21:32').click();
  await expect(undo(page)).toBeFocused();
  await page.getByRole('button', { name: 'Back to results' }).click();
  await hit.click();
  await expect(page.locator('.transcript-line.is-cited')).toHaveText(long);
  await expect(section(page).getByRole('listitem')).toHaveCount(2);
});

for (const press of ['double click', 'held Enter', 'double Enter'] as const)
  test(`a ${press} on Remove mark takes off that one mark`, async ({
    page,
  }) => {
    const three = transcript.filter(({ text }) =>
      [fee, friday, long].includes(text),
    );
    await open(page, { audio: false, lines: three });
    const button = remove(page, '0:01');
    if (press === 'double click') await doubleClickInPlace(page, button);
    else {
      await button.focus();
      if (press === 'held Enter') await holdKey(page);
      else {
        await page.keyboard.press('Enter');
        await expect(undo(page)).toBeFocused();
        await page.keyboard.press('Enter');
      }
    }
    await pause(page);
    await expect(section(page).getByRole('heading')).toHaveText('Marks (2)');
    await expect(undo(page)).toBeFocused();
    expect(await marked(page)).toEqual([698_000, 1_292_000]);
  });
