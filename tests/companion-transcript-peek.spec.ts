// The companion's live transcript peek: a read-only, chat-like view of the
// last transcript lines. Fictional stand-in fixtures only: the native
// projection (engine::TRANSCRIPT_PEEK_LINES) is mirrored by the fixture; no
// microphone, provider or network request is involved.
import { expect, test, type Page } from '@playwright/test';
import type {} from './fixtures/native-microphone';
import type {} from './fixtures/native-meeting-qa';
import type { Segment } from '../src/lib/types';

async function openCompanion(page: Page, height = 76) {
  await page.emulateMedia({ reducedMotion: 'reduce' });
  await page.setViewportSize({ width: 320, height });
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
  await page.goto('/?window=cue&live');
  await page.waitForFunction(() => !!window.liveTest);
  await page.evaluate(() => window.liveTest.start());
  return page.locator('header.companion-bar');
}

const line = (
  id: string,
  atMs: number,
  speaker: string,
  text: string,
  partial?: boolean,
): Segment => ({ id, atMs, speaker, text, ...(partial ? { partial } : {}) });

async function setLines(page: Page, lines: Segment[]) {
  await page.evaluate(
    (transcript) => window.liveTest.publish({ transcript }),
    lines,
  );
}

const toggle = (page: Page) =>
  page.locator('header.companion-bar .companion-transcript-toggle');

const peek = (page: Page) =>
  page.getByRole('region', { name: 'Live transcript' });

test('the bar shows that transcription is working, and the peek says so when nothing has come yet', async ({
  page,
}) => {
  await openCompanion(page);
  await expect(toggle(page)).toHaveAccessibleName('Live transcript, 0 lines');
  await expect(toggle(page)).toHaveAttribute(
    'title',
    'Nothing transcribed yet. Show live transcript',
  );
  await expect(toggle(page)).toHaveText('0');
  await expect(toggle(page)).toHaveAttribute('aria-expanded', 'false');

  await setLines(page, [
    line('t1', 1_000, 'You', 'Fictional: the seedlings arrive Tuesday.'),
  ]);
  await expect(toggle(page)).toHaveText('1');
  await expect(toggle(page)).toHaveAccessibleName('Live transcript, 1 line');
  await expect(toggle(page)).toHaveAttribute(
    'title',
    'Transcribing: 1 line so far. Show the latest lines',
  );

  await setLines(page, []);
  await page.setViewportSize({ width: 320, height: 232 });
  await toggle(page).click();
  await expect(peek(page)).toContainText('Nothing transcribed yet.');
  await expect(peek(page)).not.toContainText('Lines appear here');
});

for (const [size, height] of [
  ['standard', 232],
  ['large', 276],
] as const) {
  test(`chat-like turns, a forming line that settles in place, and it fits the ${size} size`, async ({
    page,
  }) => {
    await openCompanion(page, height);
    if (size === 'large')
      await page.evaluate(() => window.liveTest.setQuestionSize('large'));
    await setLines(page, [
      line(
        't1',
        1_000,
        'Speaker 1',
        'Fictional: shall we start with the rota?',
      ),
      line('t2', 3_000, 'Speaker 1', 'It needs two more names.'),
      line('t3', 14_000, 'Speaker 1', 'Also the seed order.'),
      line('t4', 16_000, 'You', 'I can take Saturday', true),
    ]);
    await toggle(page).focus();
    await page.keyboard.press('Enter');
    const view = peek(page);
    await expect(view).toBeVisible();
    await expect(toggle(page)).toHaveAttribute('aria-expanded', 'true');

    // One name above a run; a pause starts a second bubble under it.
    const turns = view.locator('.companion-transcript-turn');
    await expect(turns).toHaveCount(2);
    await expect(turns.nth(0).locator('.companion-transcript-who')).toHaveText(
      /Speaker 1\s*0:01/,
    );
    await expect(
      turns.nth(0).locator('.companion-transcript-bubble'),
    ).toHaveCount(2);
    await expect(
      turns.nth(0).locator('.companion-transcript-bubble').first(),
    ).toHaveText(
      'Fictional: shall we start with the rota? It needs two more names.',
    );

    // The forming line is marked, then settles in place with the same layout.
    const forming = view.locator('.companion-transcript-forming');
    await expect(forming).toHaveText('I can take Saturday');
    await expect(forming).toHaveAttribute('title', 'Still forming');
    const before = (await turns.nth(1).boundingBox())!;
    await setLines(page, [
      line(
        't1',
        1_000,
        'Speaker 1',
        'Fictional: shall we start with the rota?',
      ),
      line('t2', 3_000, 'Speaker 1', 'It needs two more names.'),
      line('t3', 14_000, 'Speaker 1', 'Also the seed order.'),
      line('t4', 16_000, 'You', 'I can take Saturday.'),
    ]);
    await expect(forming).toHaveCount(0);
    await expect(turns).toHaveCount(2);
    const after = (await turns.nth(1).boundingBox())!;
    expect(Math.abs(after.y - before.y)).toBeLessThanOrEqual(2);

    // Everything fits the companion window.
    const fits = await page.evaluate(() => ({
      width: document.documentElement.scrollWidth <= innerWidth,
      height: document.querySelector('main')!.scrollHeight <= innerHeight,
    }));
    expect(fits).toEqual({ width: true, height: true });

    // Escape closes it and returns focus to the toggle.
    await view.locator('.companion-transcript-scroll').focus();
    await page.keyboard.press('Escape');
    await expect(peek(page)).toHaveCount(0);
    await expect(toggle(page)).toBeFocused();
  });
}

test('it follows new lines, offers the way back when scrolled up, and never takes focus', async ({
  page,
}) => {
  await openCompanion(page, 232);
  const many = Array.from({ length: 14 }, (_, i) =>
    line(
      `m${i}`,
      (i + 1) * 9_000,
      i % 2 ? 'You' : 'Speaker 1',
      `Fictional line ${i}.`,
    ),
  );
  await setLines(page, many);
  await toggle(page).click();
  const scroll = peek(page).locator('.companion-transcript-scroll');
  const atEnd = () =>
    scroll.evaluate(
      (el) => el.scrollHeight - el.clientHeight - el.scrollTop <= 24,
    );
  await expect.poll(atEnd).toBe(true);

  // Focus is somewhere else; a new line must not move it.
  await toggle(page).focus();
  await setLines(page, [
    ...many,
    line('m14', 200_000, 'You', 'Fictional newest line.'),
  ]);
  await expect(peek(page)).toContainText('Fictional newest line.');
  await expect(toggle(page)).toBeFocused();
  await expect.poll(atEnd).toBe(true);

  // Scrolled up to read: new lines do not pull the view; Latest brings it back.
  await scroll.evaluate((el) => {
    el.scrollTop = 0;
    el.dispatchEvent(new Event('scroll'));
  });
  await setLines(page, [
    ...many,
    line('m14', 200_000, 'You', 'Fictional newest line.'),
    line('m15', 210_000, 'Speaker 1', 'Fictional later line.'),
  ]);
  const latest = peek(page).getByRole('button', { name: 'Latest' });
  await expect(latest).toBeVisible();
  expect(await atEnd()).toBe(false);
  await latest.click();
  await expect.poll(atEnd).toBe(true);
  await expect(latest).toHaveCount(0);
});

test('a new cue closes the peek, and the notebook is one step away', async ({
  page,
}) => {
  await openCompanion(page, 232);
  await setLines(page, [line('t1', 1_000, 'You', 'Fictional opening line.')]);
  await toggle(page).click();
  await expect(peek(page)).toBeVisible();
  await peek(page).getByRole('button', { name: 'Open in notebook' }).click();
  expect(
    await page.evaluate(
      () =>
        window.qaTest.calls
          .filter((c) => c.command === 'open_meeting_panel')
          .at(-1)?.args,
    ),
  ).toEqual({ panel: 'transcript' });

  await page.evaluate(() =>
    window.liveTest.say(
      'Agreed. Someone can take the first draft of the welcome guide.',
      'Who will take the first draft?',
    ),
  );
  await expect(peek(page)).toHaveCount(0);
  await expect(
    page.getByRole('heading', { name: 'Who will take the first draft?' }),
  ).toBeVisible();
});

test('transcript peek keeps up to 120 lines and supports height toggle, keyboard arrows, and pointer drag resizing', async ({
  page,
}) => {
  await page.addInitScript(() => {
    (
      window as typeof window & { standInTranscriptMaxHeight?: number }
    ).standInTranscriptMaxHeight = 460;
  });
  await openCompanion(page, 232);
  const many = Array.from({ length: 130 }, (_, i) =>
    line(
      `l${i}`,
      (i + 1) * 20_000,
      i % 2 ? 'You' : 'Speaker 1',
      `Fictional line ${i}.`,
    ),
  );
  await setLines(page, many);
  await expect(toggle(page).locator('.companion-transcript-count')).toHaveText(
    '99+',
  );
  await toggle(page).click();
  const view = peek(page);
  await expect(view).toBeVisible();
  // Only the last 120 lines are projected into the peek (turns 0..9 dropped).
  await expect(view).not.toContainText('Fictional line 9.');
  await expect(view).toContainText('Fictional line 10.');
  await expect(view).toContainText('Fictional line 129.');

  // Header height toggle expands from 232 to 392 and back cleanly.
  const expand = view.getByRole('button', { name: 'Expand transcript height' });
  // The name says what the button does; it is not also a pressed toggle.
  await expect(expand).not.toHaveAttribute('aria-pressed');
  await expand.click();
  await page.setViewportSize({ width: 320, height: 392 });
  await expect
    .poll(() => page.evaluate(() => window.liveTest.transcriptHeight()))
    .toBe(392);
  const compact = view.getByRole('button', {
    name: 'Compact transcript height',
  });
  await expect(compact).not.toHaveAttribute('aria-pressed');
  // Long enough after the last press there that this one is a new one.
  await page.waitForTimeout(650);
  await compact.click();
  await page.setViewportSize({ width: 320, height: 232 });
  await expect
    .poll(() => page.evaluate(() => window.liveTest.transcriptHeight()))
    .toBe(232);

  // Separator supports keyboard arrows and clamps to the work-area cap (460).
  const resize = view.getByRole('separator', {
    name: 'Resize live transcript height',
  });
  await resize.focus();
  await page.keyboard.press('ArrowUp');
  await expect
    .poll(() => page.evaluate(() => window.liveTest.transcriptHeight()))
    .toBe(256);
  await page.keyboard.press('End');
  await expect
    .poll(() => page.evaluate(() => window.liveTest.transcriptHeight()))
    .toBe(460);
  await page.keyboard.press('Home');
  await expect
    .poll(() => page.evaluate(() => window.liveTest.transcriptHeight()))
    .toBe(232);

  // When anchored at bottom, dragging the top edge upward grows height cleanly.
  await page.evaluate(() => window.liveTest.anchor('bottom'));
  // The handle moves to the top edge; measure it only once it is there.
  await expect(resize).toHaveClass(/is-top-edge/);
  const box = (await resize.boundingBox())!;
  await page.mouse.move(box.x + box.width / 2, box.y + box.height / 2);
  await page.mouse.down();
  await page.mouse.move(box.x + box.width / 2, box.y - 120);
  await page.mouse.up();
  await expect
    .poll(() => page.evaluate(() => window.liveTest.transcriptHeight()))
    .toBeGreaterThanOrEqual(340);

  // Escape during a drag puts the height back and leaves the peek open,
  // even when focus was on the body before the drag began.
  const dragged = await page.evaluate(() => window.liveTest.transcriptHeight());
  await page.evaluate(() => (document.activeElement as HTMLElement).blur());
  const again = (await resize.boundingBox())!;
  await page.mouse.move(again.x + again.width / 2, again.y + again.height / 2);
  await page.mouse.down();
  await page.mouse.move(again.x + again.width / 2, again.y + 40);
  await page.keyboard.press('Escape');
  await page.mouse.up();
  await expect(view).toBeVisible();
  await expect
    .poll(() => page.evaluate(() => window.liveTest.transcriptHeight()))
    .toBe(dragged);
});
