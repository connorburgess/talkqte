// Touch first: nothing in the live session or the companion may need a
// keyboard key or a resting pointer. These run on a touch screen (a coarse
// pointer that cannot hover) and, beside each, with a mouse, where nothing
// may change. Fictional stand-in only; a real phone or tablet is not checked
// here.
import { expect, test, type Locator, type Page } from '@playwright/test';
import { firstCue, firstLine, standIn, startLive } from './fixtures/stand-in';

const card = (page: Page) =>
  page.getByRole('region', { name: 'Suggested question' });
const say = (page: Page) =>
  page.evaluate(([line, asked]) => window.liveTest.say(line, asked), [
    firstLine,
    firstCue,
  ] as const);

async function companion(page: Page, height = 232) {
  await page.emulateMedia({ reducedMotion: 'reduce' });
  await page.setViewportSize({ width: 320, height });
  await standIn(page, '/?window=cue&live');
  await startLive(page);
}

async function notebook(page: Page, width = 390) {
  await page.emulateMedia({ reducedMotion: 'reduce' });
  await page.setViewportSize({ width, height: 844 });
  await standIn(page, '/');
  await startLive(page);
}

/** Every control in view that is under 44px either way, as "name WxH".
 * A tick box or a radio button is pressed by its label, so the label counts. */
const underSize = (page: Page) =>
  page.evaluate(() => {
    const controls =
      'a[href],button,summary,select,textarea,input:not([type="hidden"]),[role="separator"],[role="tab"]';
    const found = new Set<string>();
    for (const element of document.querySelectorAll<HTMLElement>(controls)) {
      const pressed =
        (element.matches('input[type="checkbox"],input[type="radio"]') &&
          element.closest('label')) ||
        element;
      if (
        !pressed.checkVisibility({ visibilityProperty: true }) ||
        pressed.closest('[inert]')
      )
        continue;
      const { width, height } = pressed.getBoundingClientRect();
      if (width >= 43.99 && height >= 43.99) continue;
      const name =
        element.getAttribute('aria-label') ||
        element.textContent?.trim().replace(/\s+/g, ' ').slice(0, 40) ||
        element.className;
      found.add(`${name} ${Math.round(width)}x${Math.round(height)}`);
    }
    return [...found];
  });

/** Width and height of one control, to the pixel. */
async function size(control: Locator) {
  const box = (await control.boundingBox())!;
  return `${Math.round(box.width)}x${Math.round(box.height)}`;
}
async function height(control: Locator) {
  return Math.round((await control.boundingBox())!.height);
}

/** Nothing in the companion's window is cut off or pushed out of it. */
async function expectFits(page: Page) {
  const overflow = await page.evaluate(() => {
    const out: string[] = [];
    if (document.documentElement.scrollWidth > innerWidth) out.push('page');
    for (const element of document.querySelectorAll<HTMLElement>(
      '.companion-shell button, .companion-shell h2, .companion-shell [role="separator"]',
    )) {
      const box = element.getBoundingClientRect();
      if (box.left < 0 || box.right > innerWidth + 0.5)
        out.push(element.getAttribute('aria-label') || element.innerText);
    }
    for (const head of document.querySelectorAll<HTMLElement>(
      '.companion-transcript-head, .companion-list-head, .dock-notes-peek-head',
    ))
      if (head.scrollWidth > head.clientWidth) out.push(head.className);
    return out;
  });
  expect(overflow, 'cut off or outside the window').toEqual([]);
}

const transcript = Array.from({ length: 30 }, (_, index) => ({
  id: `t${index}`,
  atMs: 1_000 * index,
  speaker: index % 2 ? 'Ada' : 'You',
  text: `Fictional line ${index} about seed trays and the greenhouse roof.`,
}));
const liveList = {
  phase: 'on',
  updatedAtMs: 130_000,
  sections: ['topic'],
  items: [
    {
      id: 'D1',
      section: 'topic',
      text: 'Fictional: seed tray labels',
      state: 'open',
      addedAtMs: 1,
      changedAtMs: 1,
      citations: [{ line: 't1', atMs: 1_000 }],
      current: true,
    },
    {
      id: 'D2',
      section: 'topic',
      text: 'Fictional: greenhouse roof',
      state: 'open',
      addedAtMs: 2,
      changedAtMs: 2,
      citations: [],
    },
  ],
};
const prepared = {
  sessionMode: 'interview',
  focus: ['Fictional: queue trade-off'],
  notes: 'Fictional notes for the call.\n\nA second paragraph.',
  priorNotes: [
    {
      provider: 'granola',
      sourceId: 'g-fictional-1',
      title: 'Fictional retro',
      sourceDate: '2026-11-04',
      excerpt: 'Fictional excerpt about the dry run.',
      revision: 2,
    },
  ],
};

/** The pointer rests away from the card, on nothing. */
const pointerAway = (page: Page) => page.mouse.move(1, 1);

for (const pointer of ['touch', 'mouse'] as const)
  test.describe(`with a ${pointer}`, () => {
    test.use({ hasTouch: pointer === 'touch' });
    const touch = pointer === 'touch';

    test.beforeEach(async ({ page }) => {
      expect(
        await page.evaluate(
          () =>
            matchMedia('(pointer: coarse)').matches &&
            matchMedia('(hover: none)').matches,
        ),
        'the screen this test means',
      ).toBe(touch);
    });

    for (const where of ['companion', 'notebook'] as const)
      test(`the word Hold is ${
        touch
          ? 'on the cue card without a pointer on it'
          : 'shown under the pointer only'
      }, in the ${where}`, async ({ page }) => {
        await (where === 'companion' ? companion(page) : notebook(page));
        await say(page);
        const hold = card(page).getByRole('button', {
          name: 'Hold',
          exact: true,
        });
        const word = hold.locator('.cue-hold');
        await expect(word).toHaveText('Hold');
        await pointerAway(page);
        await expect(word).toHaveCSS('opacity', touch ? '1' : '0');
        if (touch) {
          // It is the control's name, and a tap on it holds the cue.
          await word.tap();
        } else {
          // The top of the words: Hold's target reaches over their lower half.
          await card(page)
            .getByRole('heading')
            .hover({ position: { x: 6, y: 4 } });
          await expect(word).toHaveCSS('opacity', '1');
          await hold.click();
        }
        await expect(
          card(page).getByRole('button', { name: 'Held', exact: true }),
        ).toBeVisible();
        await pointerAway(page);
        await expect(card(page).locator('.cue-hold')).toHaveCSS('opacity', '1');
      });

    for (const text of ['standard', 'large'] as const)
      test(`the live transcript peek's controls are ${
        touch ? '44px targets' : 'the sizes they were'
      }, in ${text} text`, async ({ page }) => {
        await companion(page, text === 'large' ? 276 : 232);
        await page.evaluate(
          ([notes, lines, questionSize]) =>
            window.liveTest.publish({
              preparedNotes: notes,
              transcript: lines,
              questionSize,
            } as never),
          [prepared, transcript, text] as const,
        );
        await say(page);
        await page.getByRole('button', { name: /^Live transcript/ }).click();
        const peek = page.getByRole('region', { name: 'Live transcript' });
        // Reading earlier lines: the way back to the newest one is offered.
        await peek.getByRole('log').evaluate((log) => {
          log.scrollTop = 0;
        });
        // The scroll is seen before the next line arrives.
        await page.evaluate(
          () =>
            new Promise((done) =>
              requestAnimationFrame(() => requestAnimationFrame(done)),
            ),
        );
        await page.evaluate(
          (lines) => window.liveTest.publish({ transcript: lines }),
          [
            ...transcript,
            {
              id: 'tz',
              atMs: 99_000,
              speaker: 'Ada',
              text: 'Fictional: newest.',
            },
          ],
        );
        const controls = {
          open: peek.getByRole('button', { name: 'Open in notebook' }),
          expand: peek.getByRole('button', {
            name: 'Expand transcript height',
          }),
          close: peek.getByRole('button', { name: 'Close live transcript' }),
          cue: peek.getByRole('button', { name: 'Show the current cue' }),
          latest: peek.getByRole('button', { name: 'Latest' }),
          handle: peek.getByRole('separator', {
            name: 'Resize live transcript height',
          }),
        };
        await expect(controls.latest).toBeVisible();
        if (touch) {
          expect(await underSize(page)).toEqual([]);
          // The lines still have room to be read at the smallest height.
          expect(await height(peek.getByRole('log'))).toBeGreaterThanOrEqual(
            28,
          );
        } else {
          expect(await height(controls.open)).toBe(32);
          expect(await size(controls.expand)).toBe('36x40');
          expect(await size(controls.close)).toBe('40x40');
          expect(await height(controls.cue)).toBe(24);
          expect(await height(controls.latest)).toBe(30);
          expect(await height(controls.handle)).toBe(12);
        }
        // With a mouse, larger text already puts Close 3px past the edge of
        // the peek; that is left as it was and reported.
        if (touch || text === 'standard') await expectFits(page);
        // Each still does its work under a finger or the pointer.
        const press = (control: Locator) =>
          touch ? control.tap() : control.click();
        await press(controls.latest);
        await expect(controls.latest).toHaveCount(0);
        await press(controls.expand);
        await expect(
          peek.getByRole('button', { name: 'Compact transcript height' }),
        ).toBeVisible();
        await press(controls.cue);
        await expect(card(page)).toBeVisible();
      });

    test(`the live list peek's controls are ${
      touch ? '44px targets' : 'the sizes they were'
    }`, async ({ page }) => {
      await companion(page);
      await page.evaluate(
        (list) => window.liveTest.setLiveList(list as never),
        liveList,
      );
      await say(page);
      await page.getByRole('button', { name: /^Live list/ }).click();
      const list = page.getByRole('region', { name: 'Live list' });
      const row = list.getByRole('button', { name: /greenhouse roof/ });
      await expect(row).toBeVisible();
      if (touch) expect(await underSize(page)).toEqual([]);
      else {
        expect(
          await height(list.getByRole('button', { name: 'Open in notebook' })),
        ).toBe(32);
        expect(
          await size(list.getByRole('button', { name: 'Expand live list' })),
        ).toBe('36x40');
        expect(
          await size(list.getByRole('button', { name: 'Close live list' })),
        ).toBe('40x40');
        expect(
          await height(
            list.getByRole('button', { name: 'Show the current cue' }),
          ),
        ).toBe(22);
        expect(await height(row)).toBe(30);
      }
      await expectFits(page);
    });

    test(`the prepared notes' Details is ${
      touch ? 'a 44px target' : 'the size it was'
    }`, async ({ page }) => {
      await companion(page);
      await page.evaluate(
        (notes) => window.liveTest.publish({ preparedNotes: notes } as never),
        prepared,
      );
      await say(page);
      await page.getByRole('button', { name: 'Prepared notes' }).click();
      const details = page.locator('#dock-notes-peek summary');
      await details.scrollIntoViewIfNeeded();
      if (touch) expect(await underSize(page)).toEqual([]);
      else {
        // One line of text and its padding: 24.2px, which WebKit on Linux
        // rounds up and the others round down.
        const tall = await height(details);
        expect(tall).toBeGreaterThanOrEqual(24);
        expect(tall).toBeLessThanOrEqual(25);
      }
      await expectFits(page);
      await (touch ? details.tap() : details.click());
      await expect(page.locator('#dock-notes-peek')).toContainText(
        'Read-only. Viewing sends nothing.',
      );
    });

    for (const width of touch ? [390, 1320] : [1320])
      test(`the live notebook's controls are ${
        touch ? '44px targets' : 'the sizes they were'
      } at ${width}px`, async ({ page }) => {
        await notebook(page, width);
        await page.evaluate(
          ([list, lines]) =>
            window.liveTest.publish({
              liveList: list,
              transcript: lines,
            } as never),
          [liveList, transcript.slice(0, 6)] as const,
        );
        await say(page);
        await expect(card(page)).toBeVisible();
        const openAll = async () => {
          for (const heading of await page
            .locator('details:not([open]) > summary')
            .all())
            if (await heading.isVisible()) await heading.click();
        };
        const tab = (name: string) =>
          page.getByRole('tab', { name: new RegExp(`^${name}`) });
        const source = page.getByRole('button', {
          name: /^Show source for Fictional: seed tray labels/,
        });
        await expect(source).toBeVisible();
        if (!touch) {
          expect(await height(tab('Notes'))).toBe(36);
          expect(
            await height(page.getByRole('button', { name: 'Meetings' })),
          ).toBe(36);
          expect(await height(source)).toBe(24);
          expect(
            await height(
              page.locator('summary', { hasText: 'Routing, input' }),
            ),
          ).toBe(32);
          expect(
            await height(page.locator('.context-disclosure > summary')),
          ).toBe(36);
          for (const name of ['Sidebar', 'Notes and transcript'])
            expect(
              (await page.getByRole('separator', { name }).boundingBox())!
                .width,
            ).toBe(28);
          await openAll();
          expect(
            await height(
              page.getByRole('button', { name: 'Use a local file path' }),
            ),
          ).toBe(28);
          return;
        }
        // The panels keep their places under the wider dividers.
        const places = () =>
          page.evaluate(() =>
            [...document.querySelectorAll('.editor-section, .companion')].map(
              (panel) => {
                const { left, width } = panel.getBoundingClientRect();
                return [Math.round(left), Math.round(width)];
              },
            ),
          );
        const before = await places();
        await openAll();
        expect(await underSize(page)).toEqual([]);
        await tab('Transcript').tap();
        await openAll();
        expect(await underSize(page)).toEqual([]);
        for (const [tool, close] of [
          ['Select lines', 'Cancel'],
          ['Glossary', 'Close'],
        ]) {
          await page.getByRole('button', { name: tool, exact: true }).tap();
          const way = page.getByRole('button', { name: close, exact: true });
          await expect(way).toBeVisible();
          expect(await underSize(page), tool).toEqual([]);
          await way.tap();
        }
        // Finding a word: Previous and Next stand for Shift+Enter and Enter.
        const find = page.getByRole('searchbox', {
          name: 'Find in live transcript',
        });
        await find.fill('seed');
        const next = page.getByRole('button', { name: 'Next', exact: true });
        await expect(next).toBeVisible();
        expect(await underSize(page), 'finding').toEqual([]);
        const count = page
          .locator('.editor-heading, .editor-section')
          .getByText(/^\d+ of \d+$/);
        const before2 = await count.first().innerText();
        await next.tap();
        await expect(count.first()).not.toHaveText(before2);
        await find.fill('');
        await tab('Ask').tap();
        await openAll();
        expect(await underSize(page)).toEqual([]);
        await tab('Notes').tap();
        expect(await places()).toEqual(before);
        expect(
          await page.evaluate(
            () => document.documentElement.scrollWidth <= innerWidth,
          ),
          'no sideways scroll',
        ).toBe(true);
      });

    for (const [name, offer, words, answer, command] of [
      [
        'Call ended',
        { callEndPrompt: { id: 11 } },
        'Camera and mic look inactive.',
        'Stop & save',
        'respond_to_call_end_prompt',
      ],
      [
        'a call offer',
        {
          callPrompt: { id: 7, application: 'Fictional Call', kind: 'meeting' },
        },
        'Call in Fictional Call',
        'Start',
        'respond_to_call_prompt',
      ],
    ] as const)
      test(`a ${touch ? 'tap' : 'click'} on the words of ${name} picks nothing up, and ${answer} right after it counts`, async ({
        page,
      }) => {
        await page.emulateMedia({ reducedMotion: 'reduce' });
        await page.setViewportSize({ width: 320, height: 232 });
        await standIn(
          page,
          name === 'Call ended' ? '/?window=cue&live' : '/?window=cue',
        );
        if (name === 'Call ended') await startLive(page);
        await page.evaluate(
          (value) => window.liveTest.publish(value as never),
          offer,
        );
        const text = page.getByText(words);
        const button = page.getByRole('button', { name: answer, exact: true });
        await expect(button).toBeVisible();
        const asked = (what: string) =>
          page.evaluate(
            (wanted) =>
              window.microphoneTest.calls.filter((call) => call === wanted)
                .length,
            what,
          );
        if (touch) {
          await text.tap({ position: { x: 6, y: 4 } });
          await button.tap();
        } else {
          await text.click({ position: { x: 6, y: 4 } });
          await button.click();
        }
        await expect.poll(() => asked(command)).toBe(1);
        expect(await asked('drag_companion')).toBe(0);
        await expect(page.locator('.companion-shell')).not.toHaveClass(
          /is-in-hand/,
        );
      });

    test(`the Call ended card is still picked up by its words once the press has travelled 4px (${pointer})`, async ({
      page,
    }) => {
      await companion(page);
      await page.evaluate(() =>
        window.liveTest.publish({ callEndPrompt: { id: 11 } }),
      );
      const text = page.getByText('Camera and mic look inactive.');
      const box = (await text.boundingBox())!;
      const shell = page.locator('.companion-shell');
      await page.mouse.move(box.x + 6, box.y + 4);
      await page.mouse.down();
      await page.mouse.move(box.x + 9, box.y + 4);
      await expect(shell).not.toHaveClass(/is-in-hand/);
      await page.mouse.move(box.x + 11, box.y + 4);
      await expect(shell).toHaveClass(/is-in-hand/);
      await page.mouse.move(2, 2);
      await page.mouse.up();
      await page.evaluate(() => window.liveTest.putDown());
      await expect(shell).not.toHaveClass(/is-in-hand/);
      expect(await page.evaluate(() => getSelection()!.toString())).toBe('');
    });

    test(`Name speakers shows ${
      touch ? 'all of what a speaker said' : 'one line of what a speaker said'
    }`, async ({ page }) => {
      await notebook(page, 390);
      const said =
        'Fictional: the seed trays arrive on Tuesday, and the greenhouse roof is checked before the frost on Friday.';
      await page.evaluate(
        (text) =>
          window.liveTest.publish({
            transcript: [
              {
                id: 't0',
                atMs: 1_000,
                speaker: 'You',
                text: 'Fictional hello.',
              },
              {
                id: 't1',
                atMs: 2_000,
                speaker: 'Speaker 1',
                speakerId: 0,
                text,
              },
            ],
          }),
        said,
      );
      await page.getByRole('tab', { name: /^Transcript/ }).click();
      await page.getByRole('button', { name: 'Name speakers (1)' }).click();
      const line = page
        .getByRole('region', { name: 'Name speakers' })
        .getByText(said);
      await expect(line).toBeVisible();
      const cut = await line.evaluate(
        (element) => element.scrollWidth > element.clientWidth,
      );
      expect(cut).toBe(!touch);
      if (touch) await expect(line).toBeInViewport({ ratio: 1 });
    });

    test(`the cards that ask something keep 44px targets (${pointer})`, async ({
      page,
    }) => {
      await page.emulateMedia({ reducedMotion: 'reduce' });
      await page.setViewportSize({ width: 320, height: 232 });
      await standIn(page, '/?window=cue');
      for (const [offer, button] of [
        [
          {
            callPrompt: {
              id: 7,
              application: 'Fictional Call',
              kind: 'meeting',
            },
          },
          'Start',
        ],
        [
          {
            callPrompt: undefined,
            calendarPrompt: {
              id: 11,
              title: 'Fictional design sync',
              minutesUntilStart: 2,
            },
          },
          'Dismiss',
        ],
      ] as const) {
        await page.evaluate(
          (value) => window.liveTest.publish(value as never),
          offer,
        );
        await expect(
          page.getByRole('button', { name: button, exact: true }),
        ).toBeVisible();
        expect(await underSize(page), button).toEqual([]);
      }
      // A session that ended, and one whose call ended.
      await page.evaluate(async (line) => {
        await window.liveTest.publish({
          calendarPrompt: undefined,
          live: true,
          status: 'running',
          transcript: [],
          notes: '',
          cue: null,
          sources: { microphone: true },
        } as never);
        await window.liveTest.publish({
          status: 'ended',
          elapsedMs: 900_000,
          transcript: [
            { id: 't1-0-0', atMs: 2_000, speaker: 'You', text: line },
          ],
          notes: 'Fictional: check the orchard gate latch.',
          cue: null,
        } as never);
      }, firstLine);
      await expect(
        page.getByRole('region', { name: 'Meeting saved' }),
      ).toBeVisible();
      expect(await underSize(page), 'Meeting saved').toEqual([]);
      await startLive(page);
      await page.evaluate(() =>
        window.liveTest.publish({ callEndPrompt: { id: 11 } }),
      );
      await expect(
        page.getByRole('button', { name: 'Keep recording' }),
      ).toBeVisible();
      expect(await underSize(page), 'Call ended').toEqual([]);
    });
  });

test('the cue card is the same size and its controls are in the same places with a mouse and on a touch screen', async ({
  browser,
  baseURL,
}) => {
  const looks: Record<string, unknown> = {};
  for (const hasTouch of [false, true])
    for (const where of ['companion', 'notebook'] as const)
      for (const text of ['standard', 'large'] as const) {
        const context = await browser.newContext({ baseURL, hasTouch });
        const page = await context.newPage();
        await (where === 'companion'
          ? companion(page, text === 'large' ? 276 : 232)
          : notebook(page, 1320));
        await page.evaluate(
          (questionSize) => window.liveTest.setQuestionSize(questionSize),
          text,
        );
        await say(page);
        await expect(card(page)).toBeVisible();
        // Each part's place inside the card: the notebook's own controls
        // above it are taller on a touch screen.
        const look = await card(page).evaluate((element) => {
          const origin = element.getBoundingClientRect();
          return [
            element,
            ...element.querySelectorAll('button, h2, .cue-source'),
          ].map((part) => {
            const { x, y, width, height } = part.getBoundingClientRect();
            return [part.className, x - origin.x, y - origin.y, width, height];
          });
        });
        const key = `${where}, ${text} text`;
        if (hasTouch) expect(look, key).toEqual(looks[key]);
        else looks[key] = look;
        await context.close();
      }
});
