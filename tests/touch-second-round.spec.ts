// Touch first, second round: the companion bar says its status in words on a
// press, Meetings offers nothing to drag on a touch screen, a refused copy
// names no key, and the screens outside the session have 44px targets. Each
// runs on a touch screen (a coarse pointer that cannot hover) and with a
// mouse, where sizes and behaviour stay as they were. Fictional stand-ins
// only; a real phone or tablet is not checked here.
import { expect, test, type Locator, type Page } from '@playwright/test';
import { readFileSync } from 'node:fs';
import { firstCue, firstLine, standIn, startLive } from './fixtures/stand-in';
import type {} from './fixtures/native-meeting-history';

const card = (page: Page) =>
  page.getByRole('region', { name: 'Suggested question' });

/** The companion with a cue waiting and cues stopped by the provider. */
async function stoppedCompanion(page: Page) {
  await page.emulateMedia({ reducedMotion: 'reduce' });
  await page.setViewportSize({ width: 320, height: 232 });
  await standIn(page, '/?window=cue&live');
  await startLive(page);
  await page.evaluate(([line, asked]) => window.liveTest.say(line, asked), [
    firstLine,
    firstCue,
  ] as const);
  await expect(card(page)).toBeVisible();
  await page.evaluate(() =>
    window.liveTest.publish({
      model: 'stopped',
      modelIssue: 'keyRateLimited',
    } as never),
  );
  await expect(page.locator('.companion-status')).toContainText('Limit');
}

const REASON =
  'Cues stopped: Anthropic is limiting requests for your API key. Nothing more will be sent and it will not retry; wait a minute, then turn the model connection on again.';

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
        element.id ||
        element.className;
      found.add(`${name} ${Math.round(width)}x${Math.round(height)}`);
    }
    return [...found];
  });

/** Opens every closed heading in view, and those inside them. */
async function openAll(page: Page, within: Locator = page.locator('body')) {
  const stuck: string[] = [];
  for (let round = 0; round < 3; round++)
    for (const heading of await within
      .locator('details:not([open]) > summary')
      .all())
      if (await heading.isVisible())
        await heading
          .click({ timeout: 2_000 })
          .catch(async () => stuck.push(await heading.innerText()));
  expect(stuck, 'headings that would not open').toEqual([]);
}

async function size(control: Locator) {
  const box = (await control.boundingBox())!;
  return `${Math.round(box.width)}x${Math.round(box.height)}`;
}
async function height(control: Locator) {
  return Math.round((await control.boundingBox())!.height);
}
// A size that comes from a line of text is a pixel more with the fonts and
// rounding of Linux, so "as it was" allows one pixel either way.
const within = (size: number, was: number, what: string) =>
  expect(Math.abs(size - was), `${what}: ${size}, was ${was}`).toBeLessThan(2);
const noSidewaysScroll = async (page: Page, where: string) =>
  expect(
    await page.evaluate(
      () => document.documentElement.scrollWidth <= innerWidth,
    ),
    `no sideways scroll: ${where}`,
  ).toBe(true);

/** The stand-in with another fixture in place of the app's entry point. */
async function withFixture(page: Page, fixture: string, path: string) {
  await page.route('**/*', async (route) => {
    if (route.request().resourceType() !== 'document') return route.continue();
    const response = await route.fetch();
    await route.fulfill({
      response,
      body: (await response.text()).replace(
        '/src/main.tsx',
        `/tests/fixtures/${fixture}.ts`,
      ),
    });
  });
  await page.goto(path);
}

/** Meetings with three fictional meetings, one of them in a folder. */
async function meetings(page: Page, width: number) {
  await page.setViewportSize({ width, height: 900 });
  await standIn(page, '/');
  await page.evaluate(() => {
    const common = { durationMs: 60_000, sources: 'both' as const };
    window.historyTest.add({
      ...common,
      title: 'Visible Apple',
      startedAtMs: Date.parse('2026-01-15T12:00:00Z'),
      notes: 'A fictional note.',
      focus: ['Fictional: the gate latch'],
      meetingNotes: '## Fictional\n\n- A kept model note.',
      application: 'Fictional Call',
      speakerNames: { 0: 'Ada' },
      transcript: [
        {
          atMs: 1_000,
          label: 'you',
          text: 'A fictional garden conversation.',
        },
        {
          atMs: 5_000,
          label: 'them',
          speakerId: 0,
          marked: true,
          text: 'Fictional: the orchard gate.',
        },
        {
          atMs: 9_000,
          label: 'them',
          speakerId: 1,
          text: 'Fictional: who brings the seed trays?',
        },
      ],
      cues: [
        {
          atMs: 9_500,
          kind: 'You could ask',
          question: 'Who brings the seed trays?',
          evidence: 'Fictional: who brings the seed trays?',
        },
      ],
    });
    window.historyTest.add({
      ...common,
      title: 'Unfiled Elm',
      startedAtMs: Date.parse('2026-01-11T12:00:00Z'),
      transcript: [{ atMs: 1_000, text: 'A fictional garden conversation.' }],
      cues: [],
      notes: '',
    });
    window.historyTest.add({
      ...common,
      title: 'Garden Fig',
      startedAtMs: Date.parse('2026-01-10T12:00:00Z'),
      folder: 'Garden',
      transcript: [{ atMs: 1_000, text: 'A fictional garden conversation.' }],
      cues: [],
      notes: 'Another fictional note.',
    });
  });
  await page.getByRole('button', { name: 'Meetings', exact: true }).click();
  await expect(
    page.getByRole('button', { name: /^Visible Apple/ }),
  ).toBeVisible();
}
const openApple = async (page: Page) => {
  await page.getByRole('button', { name: /^Visible Apple/ }).click();
  await expect(
    page.getByRole('button', { name: 'Export Markdown…', exact: true }),
  ).toBeVisible();
};
const refuseClipboard = (page: Page) =>
  page.addInitScript(() => {
    Object.defineProperty(navigator, 'clipboard', { value: undefined });
  });

for (const pointer of ['touch', 'mouse'] as const)
  test.describe(`with a ${pointer}`, () => {
    test.use({ hasTouch: pointer === 'touch' });
    const touch = pointer === 'touch';
    const press = (control: Locator) =>
      touch ? control.tap() : control.click();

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

    // The press is for a touch screen: a desktop window is dragged by its
    // bar, status area included, and a click there does nothing.
    if (touch)
      test(`a tap on the bar's status shows why cues stopped, in the bar, and a second one puts the bar back`, async ({
        page,
      }) => {
        await stoppedCompanion(page);
        const status = page.locator('.companion-status');
        const words = page.locator('.companion-status-words');
        const word = status.getByText('Limit', { exact: true });
        const places = () =>
          page.evaluate(() =>
            ['.companion-shell', '.companion-bar', '.cue-card'].map(
              (selector) => {
                const { x, y, width, height } = document
                  .querySelector(selector)!
                  .getBoundingClientRect();
                return [selector, x, y, width, height];
              },
            ),
          );
        const asked = () =>
          page.evaluate(() => window.microphoneTest.calls.length);
        const before = await places();
        const calls = await asked();
        await expect(words).toHaveCount(0);

        await press(word);
        await expect(words).toBeVisible();
        await expect(words).toContainText(REASON);
        await expect(words).toContainText('Mic on');
        // In the bar and nowhere else: the window, the bar and the waiting cue
        // are where they were, and nothing was asked of the app.
        const bar = (await page.locator('.companion-bar').boundingBox())!;
        const shown = (await words.boundingBox())!;
        expect(shown.y).toBeGreaterThanOrEqual(bar.y);
        expect(shown.y + shown.height).toBeLessThanOrEqual(bar.y + bar.height);
        expect(await places()).toEqual(before);
        await expect(card(page)).toBeVisible();
        await expect(page.locator('.companion-shell')).not.toHaveClass(
          /is-in-hand/,
        );
        expect(await asked()).toBe(calls);

        // A second press in the same place: the bar is back, and no control
        // under the words was pressed.
        const at = (await word.boundingBox())!;
        if (touch) await page.touchscreen.tap(at.x + 4, at.y + 4);
        else await page.mouse.click(at.x + 4, at.y + 4);
        await expect(words).toHaveCount(0);
        const pause = page.getByRole('button', { name: 'Pause cues' });
        const over = (await pause.boundingBox())!;
        await press(word);
        await expect(words).toBeVisible();
        if (touch) await page.touchscreen.tap(over.x + 20, over.y + 20);
        else await page.mouse.click(over.x + 20, over.y + 20);
        await expect(words).toHaveCount(0);
        await expect(pause).toBeVisible();
        expect(await asked()).toBe(calls);
        expect(await places()).toEqual(before);
      });

    test(`the bar's words fade at their lower edge while more of them is below, and not at the end (${pointer})`, async ({
      page,
    }) => {
      const words = page.locator('.companion-status-words');
      const show = async () => {
        if (touch) {
          const status = (await page
            .locator('.companion-status')
            .boundingBox())!;
          await page.touchscreen.tap(
            status.x + 10,
            status.y + status.height / 2,
          );
        } else {
          await page.getByRole('button', { name: 'Status in words' }).focus();
          await page.keyboard.press('Enter');
        }
        await expect(words).toBeVisible();
      };
      /** Whether the fade is drawn over the lower edge of the words. */
      const fades = () =>
        words.evaluate(
          (element) => getComputedStyle(element, '::after').opacity === '1',
        );
      const scroller = words.locator('.companion-status-words-scroll');
      /** How far the words can still be scrolled down. */
      const below = () =>
        scroller.evaluate((area) =>
          Math.round(area.scrollHeight - area.clientHeight - area.scrollTop),
        );
      const places = () =>
        page.evaluate(() =>
          ['.companion-shell', '.companion-bar', '.cue-card'].map(
            (selector) => {
              const { x, y, width, height } = document
                .querySelector(selector)!
                .getBoundingClientRect();
              return [selector, x, y, width, height];
            },
          ),
        );

      // The longest reason with a cue waiting: more lines than the bar holds.
      await stoppedCompanion(page);
      const before = await places();
      await show();
      await expect(words).toContainText(REASON);
      // The specimen sheet shows this state with the same words.
      expect(
        readFileSync('docs/brand/index.html', 'utf8')
          .replace(/<[^>]+>/g, ' ')
          .replace(/\s+/g, ' '),
      ).toContain(REASON);
      expect(await below(), 'the words can be scrolled').toBeGreaterThan(2);
      await expect.poll(fades).toBe(true);
      // The fade is still, takes no press, and moves nothing.
      expect(
        await words.evaluate((element) => {
          const fade = getComputedStyle(element, '::after');
          return [
            fade.pointerEvents,
            fade.animationName,
            fade.transitionDuration,
          ];
        }),
      ).toEqual(['none', 'none', '0s']);
      expect(await places()).toEqual(before);
      // Scrolled to the last line, nothing is below and nothing fades.
      await scroller.evaluate((area) => area.scrollTo(0, area.scrollHeight));
      expect(await below()).toBeLessThanOrEqual(2);
      await expect.poll(fades).toBe(false);
      // Back up, it fades again.
      await scroller.evaluate((area) => area.scrollTo(0, 0));
      await expect.poll(fades).toBe(true);

      // Words that fit: nothing to scroll, so nothing fades.
      await press(words);
      await expect(words).toHaveCount(0);
      await page.evaluate(() =>
        window.liveTest.publish({
          model: 'sending',
          modelIssue: undefined,
          cuesPaused: true,
        } as never),
      );
      await expect(page.locator('.companion-status')).toContainText('Cues off');
      await show();
      await expect(words).toContainText('Cues off: you paused them.');
      expect(await below()).toBeLessThanOrEqual(2);
      expect(await fades()).toBe(false);
    });

    test(`the bar's words go by themselves (${pointer})`, async ({ page }) => {
      await stoppedCompanion(page);
      await page.clock.install();
      const words = page.locator('.companion-status-words');
      if (touch)
        await page
          .locator('.companion-status')
          .getByText('Limit', { exact: true })
          .tap();
      else {
        await page.getByRole('button', { name: 'Status in words' }).focus();
        await page.keyboard.press('Space');
      }
      await expect(words).toBeVisible();
      await page.clock.fastForward(4_000);
      await expect(words).toBeVisible();
      await page.clock.fastForward(9_000);
      await expect(words).toHaveCount(0);
    });

    test(`the bar's glyphs keep their tooltips and their places (${pointer})`, async ({
      page,
    }) => {
      await stoppedCompanion(page);
      const status = page.locator('.companion-status');
      await expect(status.locator('strong.companion-title')).toHaveAttribute(
        'title',
        REASON,
      );
      await expect(
        status.locator('.companion-capture').first(),
      ).toHaveAttribute('title', /^Mic on/);
      // The pointer reaches the word itself, so its tooltip is still shown.
      const reached = await status
        .getByText('Limit', { exact: true })
        .evaluate((element) => {
          const { x, y, width, height } = element.getBoundingClientRect();
          return !!document
            .elementFromPoint(x + width / 2, y + height / 2)
            ?.closest('strong.companion-title');
        });
      expect(reached).toBe(true);
      // What the bar looked like before it took a press.
      const look = await page.evaluate(() =>
        [
          ...document.querySelectorAll(
            '.companion-bar .companion-capture, .companion-bar strong, .companion-bar .companion-control',
          ),
        ].map((part) => {
          const { x, y, width, height } = part.getBoundingClientRect();
          return [x, y, width, height].map(Math.round).join(' ');
        }),
      );
      const was = [
        '17 21 28 16',
        '52 21 16 16',
        '75 19 32 20',
        '124 7 44 44',
        '171 7 44 44',
        '218 7 44 44',
        '265 7 44 44',
      ];
      expect(look).toHaveLength(was.length);
      look.forEach((part, index) => {
        const before = was[index].split(' ').map(Number);
        part
          .split(' ')
          .forEach((side, which) =>
            within(Number(side), before[which], `part ${index + 1} (${part})`),
          );
      });
    });

    test(`a press on the bar's status ${
      touch
        ? 'that travels still picks the companion up, and shows no words'
        : 'picks the companion up at once as before, and a click there shows no words and changes nothing'
    }`, async ({ page }) => {
      await stoppedCompanion(page);
      const shell = page.locator('.companion-shell');
      const words = page.locator('.companion-status-words');
      const word = page
        .locator('.companion-status')
        .getByText('Limit', { exact: true });
      const at = (await word.boundingBox())!;
      const calls = (name?: string) =>
        page.evaluate(
          (wanted) =>
            window.microphoneTest.calls.filter(
              (call) => !wanted || call === wanted,
            ).length,
          name,
        );
      const places = () =>
        page.evaluate(() =>
          ['.companion-shell', '.companion-bar', '.cue-card'].map(
            (selector) => {
              const { x, y, width, height } = document
                .querySelector(selector)!
                .getBoundingClientRect();
              return [selector, x, y, width, height];
            },
          ),
        );
      // The system drags by this attribute in the installed app.
      expect(
        await word.evaluate(
          (element) =>
            !!element.closest('[data-tauri-drag-region]:not(header)'),
        ),
      ).toBe(!touch);
      if (!touch) {
        const before = await places();
        const asked = await calls();
        await page.mouse.move(at.x + 4, at.y + 4);
        await page.mouse.down();
        await expect(shell).toHaveClass(/is-in-hand/);
        expect(await calls('drag_companion')).toBe(1);
        await page.mouse.up();
        await page.evaluate(() => window.liveTest.putDown());
        await expect(shell).not.toHaveClass(/is-in-hand/);
        // The click that ended it showed nothing and asked for nothing else.
        await expect(words).toHaveCount(0);
        expect(await calls()).toBe(asked + 1);
        expect(await places()).toEqual(before);
        await expect(
          page.getByRole('button', { name: 'Pause cues' }),
        ).toBeVisible();
        // Nor does a click once it is put down.
        await page.mouse.click(at.x + 4, at.y + 4);
        await page.evaluate(() => window.liveTest.putDown());
        await expect(words).toHaveCount(0);
        return;
      }
      await page.mouse.move(at.x + 4, at.y + 4);
      await page.mouse.down();
      await page.mouse.move(at.x + 7, at.y + 4);
      await expect(shell).not.toHaveClass(/is-in-hand/);
      expect(await calls('drag_companion')).toBe(0);
      await page.mouse.move(at.x + 10, at.y + 4);
      await expect(shell).toHaveClass(/is-in-hand/);
      expect(await calls('drag_companion')).toBe(1);
      await page.mouse.up();
      await page.evaluate(() => window.liveTest.putDown());
      await expect(shell).not.toHaveClass(/is-in-hand/);
      await expect(words).toHaveCount(0);
    });

    test(`the keyboard shows the bar's status in words and Escape puts the bar back (${pointer})`, async ({
      page,
      browserName,
    }) => {
      // WebKit on macOS moves between buttons with Option+Tab.
      const tab =
        browserName === 'webkit' && process.platform === 'darwin'
          ? 'Alt+Tab'
          : 'Tab';
      await stoppedCompanion(page);
      const control = page.getByRole('button', { name: 'Status in words' });
      const words = page.locator('.companion-status-words');
      await expect(control).toHaveAttribute('aria-expanded', 'false');
      await control.focus();
      await page.keyboard.press('Enter');
      await expect(words).toContainText(REASON);
      await expect(control).toHaveAttribute('aria-expanded', 'true');
      await page.keyboard.press('Escape');
      await expect(words).toHaveCount(0);
      await expect(card(page)).toBeVisible();
      // The words cover the controls: reaching one puts the bar back.
      await page.keyboard.press('Enter');
      await expect(words).toBeVisible();
      // Words that need scrolling take the keyboard first in some engines.
      const pause = page.getByRole('button', { name: 'Pause cues' });
      await page.keyboard.press(tab);
      if (!(await pause.evaluate((node) => node === document.activeElement))) {
        await expect(words).toBeVisible();
        await page.keyboard.press(tab);
      }
      await expect(pause).toBeFocused();
      await expect(words).toHaveCount(0);
    });

    test(`Meetings ${
      touch
        ? 'offers nothing to drag, and its hint names Move up, Move down and the Folder menu'
        : 'keeps its drag handle and the handle’s hint'
    }`, async ({ page }) => {
      await meetings(page, touch ? 390 : 1320);
      const handle = page.getByRole('button', {
        name: 'Drag Visible Apple',
        exact: true,
      });
      const group = page.getByRole('group', { name: 'Organize Visible Apple' });
      if (!touch) {
        await expect(handle).toBeVisible();
        await expect(handle).toHaveAttribute(
          'title',
          'Drag to a folder or before another meeting. Or use Move up, Move down and Folder.',
        );
        await expect(group).not.toHaveAttribute('title', /./);
        expect(await size(handle)).toBe('32x32');
        return;
      }
      await expect(handle).toHaveCount(0);
      await expect(group).toHaveAttribute(
        'title',
        'Use Move up, Move down and the Folder menu to move this meeting.',
      );
      // What the hint names works under a finger.
      const titles = () => page.locator('.history-item-title').allInnerTexts();
      expect((await titles()).slice(0, 2)).toEqual([
        'Visible Apple',
        'Unfiled Elm',
      ]);
      await group
        .getByRole('button', { name: 'Move Visible Apple down' })
        .tap();
      await expect
        .poll(async () => (await titles()).slice(0, 2))
        .toEqual(['Unfiled Elm', 'Visible Apple']);
      // Focus stays with the meeting that moved.
      await expect(
        group.getByRole('button', { name: 'Move Visible Apple up' }),
      ).toBeFocused();
      await page
        .getByRole('combobox', { name: 'Folder for Visible Apple' })
        .selectOption('Garden');
      await expect(page.getByRole('status').first()).toBeAttached();
      await expect(
        page
          .locator('.history-folder', { hasText: 'Garden' })
          .getByRole('button', { name: /^Visible Apple/ }),
      ).toBeVisible();
    });

    test(`a refused copy says the text is selected and names no key (${pointer})`, async ({
      page,
    }) => {
      await refuseClipboard(page);
      await meetings(page, touch ? 390 : 1320);
      await openApple(page);
      // The Markdown preview.
      await press(
        page.getByRole('button', { name: 'Export Markdown…', exact: true }),
      );
      const dialog = page.getByRole('dialog');
      await press(
        dialog.getByRole('button', { name: 'Copy Markdown', exact: true }),
      );
      await expect(dialog.getByRole('status')).toHaveText(
        'Copying is blocked here. The preview text is selected, so you can copy it yourself.',
      );
      expect(
        (await page.evaluate(() => getSelection()!.toString())).trim(),
      ).toBe(((await dialog.locator('pre').textContent()) ?? '').trim());
      await press(dialog.getByRole('button', { name: 'Cancel', exact: true }));
      // A draft of the meeting notes that could not be saved.
      const notes = page.getByRole('region', {
        name: 'Meeting notes',
        exact: true,
      });
      await press(
        notes.getByRole('button', { name: 'Edit meeting notes', exact: true }),
      );
      const editor = notes.getByRole('textbox', {
        name: 'Edit saved meeting notes',
      });
      await editor.fill('Fictional draft about the seed trays.');
      await page.evaluate(() =>
        window.historyTest.failNext('Fictional disk error: read-only volume.'),
      );
      await press(
        notes.getByRole('button', { name: 'Save edit', exact: true }),
      );
      await press(
        notes.getByRole('button', { name: 'Copy draft', exact: true }),
      );
      await expect(notes).toContainText(
        'Copying is blocked here. Your draft is selected, so you can copy it yourself.',
      );
      await expect(editor).toBeFocused();
      expect(
        await editor.evaluate((field: HTMLTextAreaElement) =>
          field.value.slice(field.selectionStart, field.selectionEnd),
        ),
      ).toBe('Fictional draft about the seed trays.');
      await expect(page.locator('body')).not.toContainText(/⌘|Ctrl\+C/);
    });

    for (const width of touch ? [390, 820] : [1320]) {
      test(`Settings: every section's controls are ${
        touch ? '44px targets' : 'the sizes they were'
      } at ${width}px`, async ({ page }) => {
        await page.setViewportSize({ width, height: 900 });
        await withFixture(
          page,
          'native-direct-calendar',
          '/?dcMode=connected&live&keys=set',
        );
        await page.waitForFunction(() => !!window.directCalendarTest);
        await press(
          page.getByRole('button', { name: 'Settings', exact: true }),
        );
        const sections = page.getByRole('navigation', {
          name: 'Settings sections',
        });
        const go = async (name: string) => {
          await press(sections.getByRole('link', { name, exact: true }));
          await openAll(page);
        };
        if (!touch) {
          await go('Cues & companion');
          const companion = page.getByRole('switch', {
            name: 'Show the companion',
          });
          const box = (await companion.boundingBox())!;
          expect(box.width).toBeLessThan(24);
          expect(box.height).toBeLessThan(24);
          // The label around a switch is no box of its own with a mouse.
          expect(
            await companion.evaluate(
              (input) => getComputedStyle(input.parentElement!).display,
            ),
          ).toBe('contents');
          await go('Capture & prompts');
          within(
            await height(
              page.locator('summary', { hasText: 'Change microphone' }),
            ),
            30,
            'Change microphone',
          );
          within(
            await height(
              page.getByRole('button', { name: 'Disconnect…' }).first(),
            ),
            28,
            'Disconnect…',
          );
          return;
        }
        for (const name of await sections.getByRole('link').allInnerTexts()) {
          await go(name);
          expect(await underSize(page), name).toEqual([]);
          await noSidewaysScroll(page, name);
        }
        // A switch beside its name still works under a finger, by its box.
        await go('Cues & companion');
        const mentioned = page.getByRole('switch', { name: 'Mentioned you' });
        const was = await mentioned.isChecked();
        const box = (await mentioned.boundingBox())!;
        await page.touchscreen.tap(box.x - 8, box.y + box.height + 8);
        await expect(mentioned).toBeChecked({ checked: !was });
      });

      test(`Meetings and a saved meeting: the controls are ${
        touch ? '44px targets' : 'the sizes they were'
      } at ${width}px`, async ({ page }) => {
        await meetings(page, width);
        const folder = page.locator('.history-folder-summary', {
          hasText: 'Garden',
        });
        if (!touch) {
          expect(await height(folder)).toBe(38);
          await openApple(page);
          expect(
            await height(
              page.getByRole('button', { name: 'Select lines', exact: true }),
            ),
          ).toBe(28);
          expect(
            await height(
              page.getByRole('button', { name: 'You', exact: true }),
            ),
          ).toBe(30);
          await press(
            page.getByRole('button', { name: 'Export Markdown…', exact: true }),
          );
          expect(
            await height(
              page
                .getByRole('dialog')
                .locator('summary', { hasText: 'Choose lines' }),
            ),
          ).toBe(21);
          return;
        }
        await openAll(page);
        expect(await underSize(page), 'the list').toEqual([]);
        await page.getByRole('button', { name: 'Filters', exact: true }).tap();
        expect(await underSize(page), 'filters').toEqual([]);
        await page.getByRole('searchbox').first().fill('garden');
        await expect(
          page.getByRole('button', { name: 'Clear', exact: true }),
        ).toBeVisible();
        expect(await underSize(page), 'searching').toEqual([]);
        await noSidewaysScroll(page, 'the list');
        await page.getByRole('button', { name: 'Clear', exact: true }).tap();
        await page.getByRole('button', { name: 'New folder' }).tap();
        expect(await underSize(page), 'a new folder').toEqual([]);

        await meetings(page, width);
        await openApple(page);
        await openAll(page);
        expect(await underSize(page), 'a saved meeting').toEqual([]);
        await noSidewaysScroll(page, 'a saved meeting');
        for (const [tool, shown] of [
          ['Name speakers (1)', 'Name speakers'],
          ['Select lines', 'Select the lines to ask about'],
          ['Edit meeting notes', 'Edit saved meeting notes'],
          ['Rename', 'Meeting title'],
          ['Export Markdown…', 'Copy Markdown'],
        ]) {
          await meetings(page, width);
          await openApple(page);
          await page
            .getByRole('button', { name: tool, exact: true })
            .first()
            .tap();
          await expect(
            page
              .getByRole('heading', { name: shown })
              .or(page.getByRole('region', { name: shown, exact: true }))
              .or(page.getByRole('textbox', { name: shown }))
              .or(page.getByRole('button', { name: shown, exact: true }))
              .first(),
          ).toBeVisible();
          // A dialog covers the headings behind it.
          if (tool === 'Export Markdown…')
            await openAll(page, page.getByRole('dialog'));
          expect(await underSize(page), tool).toEqual([]);
        }
      });

      test(`prepared meetings: the agenda's and a prepared meeting's controls are ${
        touch ? '44px targets' : 'the sizes they were'
      } at ${width}px`, async ({ page }) => {
        await page.setViewportSize({ width, height: 900 });
        await withFixture(
          page,
          'native-direct-calendar',
          '/?dcMode=connected&live&keys=set',
        );
        await page.waitForFunction(() => !!window.directCalendarTest);
        const row = page.locator('.calendar-event-row', {
          hasText: 'Northwind Q4 launch readiness',
        });
        await expect(row).toBeVisible();
        const details = page.locator('.session-ready-details > summary');
        if (!touch) {
          expect(await height(details)).toBe(24);
          await row.click();
          expect(
            await height(
              page.getByRole('button', { name: 'Ad-hoc session', exact: true }),
            ),
          ).toBe(28);
          return;
        }
        expect(await underSize(page), 'the agenda').toEqual([]);
        await row.tap();
        await expect(
          page.getByRole('group', { name: /^Preparing / }),
        ).toBeVisible();
        await openAll(page);
        expect(await underSize(page), 'a prepared meeting').toEqual([]);
        await noSidewaysScroll(page, 'a prepared meeting');
      });
    }

    if (touch)
      for (const width of [390, 820])
        test(`first run: every step's controls are 44px targets at ${width}px`, async ({
          page,
        }) => {
          await page.setViewportSize({ width, height: 900 });
          await withFixture(page, 'native-microphone', '/?live-from-keys');
          await page.waitForFunction(() => !!window.providerKeysTest);
          for (const next of [
            'Next: Your keys',
            'Next: Permissions',
            'Next: First session',
            null,
          ]) {
            await expect(
              page.getByRole('button', { name: 'Skip setup' }),
            ).toBeVisible();
            await openAll(page);
            expect(await underSize(page), `before ${next}`).toEqual([]);
            await noSidewaysScroll(page, `before ${next}`);
            if (next)
              await page.getByRole('button', { name: next, exact: true }).tap();
          }
        });
  });
