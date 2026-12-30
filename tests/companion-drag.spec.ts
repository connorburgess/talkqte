// Picking the companion up by its card. Fictional stand-in only. A browser
// has no native window to move, so these check what starts a drag and what
// does not, and that nothing on the card is pressed or moved by one. Where the
// window goes is checked in src-tauri/src/companion.rs; the drag itself needs
// a person and the installed app.
import { expect, test, type Locator, type Page } from '@playwright/test';
import {
  cue,
  firstCue,
  firstLine,
  standIn,
  startLive,
} from './fixtures/stand-in';

const drags = (page: Page) =>
  page.evaluate(
    () =>
      window.microphoneTest.calls.filter((c) => c === 'drag_companion').length,
  );
/** Everything the card asked the native side for, other than to be moved. */
const answers = (page: Page) =>
  page.evaluate(() =>
    window.microphoneTest.calls.filter((c) =>
      ['inspect_cue', 'respond_to_cue', 'set_overlay'].includes(c),
    ),
  );
const shell = (page: Page) => page.locator('.companion-shell');
const card = (page: Page) =>
  page.getByRole('region', { name: 'Suggested question' });
const say = (page: Page) =>
  page.evaluate(([line, asked]) => window.liveTest.say(line, asked), [
    firstLine,
    firstCue,
  ] as const);

async function pressOn(target: Locator, at?: { x: number; y: number }) {
  const box = (await target.boundingBox())!;
  const x = box.x + (at?.x ?? box.width / 2);
  const y = box.y + (at?.y ?? box.height / 2);
  await target.page().mouse.move(x, y);
  await target.page().mouse.down();
  return { x, y };
}

/** Presses and moves a little, and says when that picked the companion up:
 * at once, only after some travel, or not at all. */
async function picksUp(target: Locator, at?: { x: number; y: number }) {
  const page = target.page();
  const before = await drags(page);
  const inHand = () =>
    shell(page).evaluate((el) => el.classList.contains('is-in-hand'));
  const { x, y } = await pressOn(target, at);
  let held: false | 'at once' | 'after travel' = false;
  if (await inHand()) held = 'at once';
  await page.mouse.move(x + 3, y);
  if (!held) expect(await inHand(), '3px is not a drag').toBe(false);
  await page.mouse.move(x + 5, y);
  if (!held && (await inHand())) held = 'after travel';
  // Let go away from every control, so a press on one is not a click.
  await page.mouse.move(2, 2);
  await page.mouse.up();
  await page.evaluate(() => window.liveTest.putDown());
  await expect(shell(page)).not.toHaveClass(/is-in-hand/);
  const asked = (await drags(page)) - before;
  expect(asked, 'held and asked to move are the same thing').toBe(held ? 1 : 0);
  return held;
}

/** Presses on the card's words and moves until they are in the hand. */
async function pickUpBy(words: Locator) {
  const { x, y } = await pressOn(words, { x: 6, y: 4 });
  await words.page().mouse.move(x + 5, y);
  await expect(shell(words.page())).toHaveClass(/is-in-hand/);
}

test.beforeEach(async ({ page }) => {
  await page.emulateMedia({ reducedMotion: 'reduce' });
  await page.setViewportSize({ width: 320, height: 232 });
  await standIn(page, '/?window=cue');
  await startLive(page);
});

test('any part of the cue card that is not a control picks the companion up, its words included', async ({
  page,
}) => {
  await say(page);
  await expect(card(page)).toBeVisible();
  // The upper half of the words; the lower half is Hold's too (below).
  for (const part of [
    card(page).locator('.cue-lead'),
    card(page).getByRole('heading'),
    card(page).locator('blockquote'),
  ])
    expect(await picksUp(part, { x: 6, y: 4 }), String(part)).toBe(
      'after travel',
    );
  // The empty edge of the card, too.
  expect(await picksUp(card(page), { x: 5, y: 100 })).toBe('after travel');
  // There is nothing to press by mistake on the bar's own edge. Its status
  // area shows its words on a press that stays, so it waits for travel too.
  expect(
    await picksUp(page.locator('header.companion-bar'), { x: 2, y: 4 }),
  ).toBe('at once');
  expect(await picksUp(page.locator('.companion-status'), { x: 6, y: 4 })).toBe(
    'after travel',
  );

  for (const control of [
    card(page).getByRole('button', { name: /^Dismiss/ }),
    page.getByRole('button', { name: 'Pause cues' }),
    page.getByRole('button', { name: 'Hide companion' }),
  ])
    expect(await picksUp(control), String(control)).toBe(false);
  // Not the other mouse button either.
  const before = await drags(page);
  await card(page)
    .getByRole('heading')
    .click({ button: 'right', position: { x: 6, y: 4 } });
  expect(await drags(page)).toBe(before);
  expect(await answers(page)).toEqual([]);
});

for (const how of ['click', 'touch'] as const)
  test(`a ${how} on the words is not a drag, and Dismiss right after it counts`, async ({
    page,
  }) => {
    await say(page);
    const words = card(page).getByRole('heading');
    const dismiss = card(page).getByRole('button', { name: /^Dismiss/ });
    if (how === 'click') {
      await words.click({ position: { x: 6, y: 4 } });
      await dismiss.click();
    } else {
      // The mouse events that a browser makes of a tap, all in one place.
      const tap = (target: Locator, x: number, y: number) =>
        target.evaluate(
          (element, [dx, dy]) => {
            const box = element.getBoundingClientRect();
            const at = {
              bubbles: true,
              cancelable: true,
              composed: true,
              detail: 1,
              clientX: box.x + dx,
              clientY: box.y + dy,
            };
            element.dispatchEvent(new MouseEvent('mousemove', at));
            element.dispatchEvent(
              new MouseEvent('mousedown', { ...at, buttons: 1 }),
            );
            element.dispatchEvent(new MouseEvent('mouseup', at));
            element.dispatchEvent(new MouseEvent('click', at));
          },
          [x, y],
        );
      await tap(words, 6, 4);
      await tap(dismiss, 10, 10);
    }
    await expect(card(page)).toHaveCount(0);
    expect(await drags(page)).toBe(0);
    expect(await answers(page)).toEqual(['respond_to_cue']);
    expect(await page.evaluate(() => getSelection()!.toString())).toBe('');
  });

test('a drag presses nothing and selects nothing, wherever it ends', async ({
  page,
}) => {
  await say(page);
  const dismiss = card(page).getByRole('button', { name: /^Dismiss/ });
  const hold = card(page).getByRole('button', { name: 'Hold', exact: true });
  for (const end of [dismiss, hold]) {
    await pressOn(card(page).getByRole('heading'), { x: 6, y: 4 });
    const box = (await end.boundingBox())!;
    await page.mouse.move(box.x + box.width / 2, box.y + box.height / 2, {
      steps: 4,
    });
    await page.mouse.up();
    await page.evaluate(() => window.liveTest.putDown());
  }
  expect(await answers(page)).toEqual([]);
  expect(await page.evaluate(() => getSelection()!.toString())).toBe('');
  await expect(card(page)).toBeVisible();

  // The controls still work after it, by pointer and by keyboard.
  await hold.click();
  await expect(
    card(page).getByRole('button', { name: 'Held', exact: true }),
  ).toBeVisible();
  await dismiss.focus();
  await page.keyboard.press('Enter');
  await expect(card(page)).toHaveCount(0);
  expect(await answers(page)).toEqual(['inspect_cue', 'respond_to_cue']);
});

test('Hold reaches over the words: a press that stays holds, one that travels drags', async ({
  page,
}) => {
  await say(page);
  const heading = card(page).getByRole('heading');
  const low = { x: 40, y: (await heading.boundingBox())!.height - 3 };
  const { x, y } = await pressOn(heading, low);
  await page.mouse.move(x + 2, y + 1);
  expect(await drags(page)).toBe(0);
  await page.mouse.move(x + 9, y + 3);
  await expect(shell(page)).toHaveClass(/is-in-hand/);
  // The window has moved with the pointer: the button comes up over Hold.
  await page.mouse.move(x, y);
  await page.mouse.up();
  await page.evaluate(() => window.liveTest.putDown());
  await expect(shell(page)).not.toHaveClass(/is-in-hand/);
  expect(await drags(page)).toBe(1);
  expect(await answers(page)).toEqual([]);

  await pressOn(heading, low);
  await page.mouse.move(x + 2, y + 1);
  await page.mouse.up();
  await expect(
    card(page).getByRole('button', { name: 'Held', exact: true }),
  ).toBeVisible();
  expect(await drags(page)).toBe(1);
  expect(await answers(page)).toEqual(['inspect_cue']);
});

test('held, only the pointer and the outer edge change; nothing is added or moved', async ({
  page,
}) => {
  await say(page);
  await expect(card(page)).toBeVisible();
  const look = () =>
    shell(page).evaluate((el) => ({
      parts: [el, ...el.querySelectorAll('*')].map((part) => {
        const { x, y, width, height } = part.getBoundingClientRect();
        // The time line runs on by itself.
        return part.closest('.cue-time')
          ? part.tagName
          : [part.tagName, x, y, width, height].join(' ');
      }),
      text: el.textContent,
      titles: el.querySelectorAll('[title]').length,
    }));
  const cursor = (target: Locator) =>
    target.evaluate((el) => getComputedStyle(el).cursor);
  const edge = () =>
    shell(page).evaluate((el) => getComputedStyle(el).borderColor);
  const heading = card(page).getByRole('heading');
  expect(await cursor(heading)).toBe('grab');
  expect(
    await cursor(card(page).getByRole('button', { name: /^Dismiss/ })),
  ).toBe('pointer');
  const [rest, restEdge] = [await look(), await edge()];
  await pickUpBy(heading);
  expect(await cursor(heading)).toBe('grabbing');
  expect(await edge()).not.toBe(restEdge);
  expect(await look()).toEqual(rest);
  // Only a word from the native side, or a late one that never comes, ends
  // it: the button coming up is not enough while the window is still held.
  await page.mouse.up();
  await expect(shell(page)).toHaveClass(/is-in-hand/);
  await page.evaluate(() => window.liveTest.putDown());
  await expect(shell(page)).not.toHaveClass(/is-in-hand/);
  await pickUpBy(heading);
  await page.mouse.up();
  await expect(shell(page)).not.toHaveClass(/is-in-hand/);
  expect(await edge()).toBe(restEdge);
});

test('a cue that comes or goes during a drag waits for the drop', async ({
  page,
}) => {
  // Held by its bar while a cue comes: the window is still the bar's size.
  await pickUpBy(page.locator('.companion-status'));
  await expect(shell(page)).toHaveClass(/is-in-hand/);
  await say(page);
  await page.evaluate(() => window.liveTest.anchor('top'));
  await expect(card(page)).toHaveCount(0);
  await page.evaluate(() => window.liveTest.putDown());
  await expect(card(page)).toBeVisible();
  await page.mouse.up();

  // Held by its card while that cue goes: the card in the hand stays.
  await pickUpBy(card(page).getByRole('heading'));
  await page.evaluate(() => window.liveTest.setCue(null));
  await page.evaluate(() => window.liveTest.anchor('top'));
  await expect(card(page).getByRole('heading')).toHaveText(firstCue);
  await page.evaluate(() => window.liveTest.putDown());
  await expect(card(page)).toHaveCount(0);
  await page.mouse.up();
});

test('a cue long enough to scroll keeps its scrolling, and the bar still moves it', async ({
  page,
}) => {
  await page.evaluate((long) => window.liveTest.setCue(long), {
    ...cue({
      kind: 'Said',
      question: 'Fictional: the compost rota needs two more names. '.repeat(8),
    }),
  });
  const words = card(page).locator('.cue-scroll');
  await expect(card(page)).toHaveClass(/fades-end/);
  expect(await words.evaluate((el) => getComputedStyle(el).cursor)).toBe(
    'auto',
  );
  expect(await picksUp(words)).toBe(false);
  await words.hover();
  await page.mouse.wheel(0, 60);
  await expect
    .poll(() => words.evaluate((el) => el.scrollTop))
    .toBeGreaterThan(0);
  expect(await picksUp(page.locator('.companion-status'), { x: 4, y: 4 })).toBe(
    'after travel',
  );
});

test('the live transcript is picked up by its heading, not by its lines or buttons', async ({
  page,
}) => {
  await page.evaluate(() =>
    window.liveTest.publish({
      transcript: Array.from({ length: 20 }, (_, i) => ({
        id: `f${i}`,
        atMs: i * 9_000,
        speaker: i % 2 ? 'You' : 'Speaker 1',
        text: `Fictional line ${i}.`,
      })),
    }),
  );
  await page.locator('.companion-transcript-toggle').click();
  const peek = page.getByRole('region', { name: 'Live transcript' });
  expect(
    await picksUp(peek.locator('.companion-transcript-title'), { x: 4, y: 4 }),
  ).toBe('at once');
  for (const part of [
    peek.locator('.companion-transcript-scroll'),
    peek.getByRole('button', { name: 'Open in notebook' }),
  ])
    expect(await picksUp(part), String(part)).toBe(false);
});

test('the height handle of the live transcript changes its height and does not pick the companion up', async ({
  page,
}) => {
  await page.locator('.companion-transcript-toggle').click();
  // At the bottom of the screen the handle is the transcript's top edge.
  await page.evaluate(() => window.liveTest.anchor('bottom'));
  const handle = page
    .getByRole('region', { name: 'Live transcript' })
    .getByRole('separator');
  await expect(handle).toHaveClass(/is-top-edge/);
  const height = () => page.evaluate(() => window.liveTest.transcriptHeight());
  await handle.press('End');
  await expect.poll(height).toBe(520);
  // What reaches the page, for when a browser handles this press differently.
  await page.evaluate(() => {
    const seen: string[] = [];
    Object.assign(window, { seen });
    for (const type of [
      'pointerdown',
      'pointerup',
      'pointercancel',
      'mousedown',
      'dragstart',
    ])
      window.addEventListener(
        type,
        (event) =>
          seen.push(
            `${type} on ${(event.target as Element).className || (event.target as Element).nodeName}`,
          ),
        true,
      );
  });
  const asked = await drags(page);
  const { x, y } = await pressOn(handle);
  await page.mouse.move(x, y + 40);
  await page.mouse.up();
  const seen = await page.evaluate(() =>
    (window as unknown as { seen: string[] }).seen.join(', '),
  );
  await expect.poll(height, `the page saw: ${seen || 'nothing'}`).toBe(480);
  expect(await drags(page)).toBe(asked);
});

test('the prepared notes and the live list are picked up by their headings, not by their contents', async ({
  page,
}) => {
  await page.evaluate(() =>
    window.liveTest.publish({
      preparedNotes: {
        sessionMode: 'meeting',
        focus: ['Compost rota'],
        notes: 'Fictional: ask who has the bin key.',
        priorNotes: [],
      },
      liveList: {
        phase: 'updated',
        updatedAtMs: 1_000,
        sections: ['topic'],
        items: [
          {
            id: 'f-topic',
            section: 'topic',
            text: 'Fictional compost rota',
            current: true,
            state: 'open',
            addedAtMs: 1_000,
            changedAtMs: 1_000,
            citations: [],
          },
        ],
      },
    } as never),
  );
  const bar = page.locator('header.companion-bar');
  for (const [toggle, title, contents] of [
    ['Prepared notes', '.dock-notes-peek-title', '.dock-notes-peek-scroll'],
    [/^Live list/, '.companion-list-title', '.companion-list-scroll'],
  ] as const) {
    await bar.getByRole('button', { name: toggle }).click();
    expect(await picksUp(page.locator(title), { x: 4, y: 4 }), title).toBe(
      'at once',
    );
    expect(await picksUp(page.locator(contents)), contents).toBe(false);
    await page.waitForTimeout(650); // A new press, not the last one's second.
    await page.keyboard.press('Escape');
    await expect(page.locator(title)).toHaveCount(0);
  }
});

test('the cue in the notebook stays where it is', async ({ page }) => {
  await page.setViewportSize({ width: 1320, height: 880 });
  await standIn(page, '/');
  await startLive(page);
  await say(page);
  const heading = page.getByRole('heading', { name: firstCue });
  await expect(heading).toBeVisible();
  await pressOn(heading, { x: 6, y: 4 });
  await page.mouse.up();
  expect(await drags(page)).toBe(0);
  expect(await heading.evaluate((el) => getComputedStyle(el).cursor)).not.toBe(
    'grab',
  );
});
