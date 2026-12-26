// Notebook marks during an active
// session. Fictional greenhouse planning fixture only: no microphone, audio
// capture, provider, or network request is involved.
import { expect, test, type Page } from '@playwright/test';
import { doubleClickInPlace, holdKey } from './fixtures/held-keys';
import type {} from './fixtures/native-microphone';
import type {} from './fixtures/native-meeting-qa';
import type {} from './fixtures/native-meeting-history';
import type { Segment } from '../src/lib/types';

import { openLiveTranscript, pressMouse } from './fixtures/live-transcript';

const both = {
  microphone: true,
  application: 'Fictional Call',
  applicationAttached: true,
};

const makeLine = (index: number, text?: string): Segment => ({
  id: `lt-${index}`,
  atMs: (index + 1) * 12_000,
  speaker: index % 2 === 0 ? 'Speaker 1' : 'You',
  ...(index % 2 === 0 ? { speakerId: 0 } : {}),
  text:
    text ??
    `Fictional greenhouse update line ${index}: checking the watering valve schedule for bed ${index + 1}.`,
});

async function publishLines(page: Page, transcript: Segment[]) {
  await page.evaluate(
    ({ sources, lines }) => {
      return window.liveTest.publish({ sources, transcript: lines });
    },
    { sources: both, lines: transcript },
  );
}

async function markThree(page: Page) {
  const lines = ['Orchard', 'Pots', 'Valve'].map((word, i) =>
    makeLine(i, word + ' delivery.'),
  );
  await publishLines(page, lines);
  const panel = page.locator('#transcript-panel');
  const buttons = panel.getByRole('button', { name: /^Mark line at/ });
  await expect(buttons).toHaveCount(3);
  for (const button of await buttons.all()) await pressMouse(page, button);
  const trigger = panel.getByRole('button', { name: /^Marks / });
  await expect(trigger).toContainText('Marks (3)');
  const list = panel.getByRole('region', { name: 'Marked lines' });
  return { panel, trigger, list, lines };
}

for (const width of [390, 1440]) {
  test.describe('Transcript marks at ' + width, () => {
    test.beforeEach(async ({ page }) => openLiveTranscript(page, width));
    test('a restored line can be marked, revisited and unmarked', async ({
      page,
    }) => {
      const panel = page.locator('#transcript-panel');
      const echo = makeLine(1, 'Water the orchard on Tuesday.');
      const publish = (kept: boolean) =>
        page.evaluate((snapshot) => window.liveTest.publish(snapshot), {
          sources: { ...both, echoes: [{ ...echo, kept }] },
          transcript: [makeLine(0), makeLine(2)],
        });
      await publish(false);
      await panel
        .getByRole('button', { name: 'Show 1 likely echo line' })
        .click();
      await panel.getByRole('button', { name: 'It was me' }).press('Enter');
      await expect
        .poll(() => page.evaluate(() => window.captureTest.echoAnswers))
        .toEqual([{ id: echo.id, keep: true }]);
      // The fixture records the command. Supply the next engine snapshot.
      await publish(true);
      const line = panel.locator('#transcript-line-lt-1');
      const mark = line.getByRole('button', { name: 'Mark line at 0:24' });
      await expect(mark).toBeFocused();
      await page.keyboard.press('Space');
      const trigger = panel.getByRole('button', {
        name: 'Marks (1)',
        exact: true,
      });
      await trigger.click();
      const list = panel.getByRole('region', { name: 'Marked lines' });
      await list.getByRole('button', { name: /Water the orchard/ }).click();
      await expect(line).toBeFocused();
      await expect(line).toBeInViewport();
      await trigger.click();
      await list
        .getByRole('button', { name: 'Remove mark at 0:24' })
        .press('Enter');
      await expect(mark).toHaveAttribute('aria-pressed', 'false');
      await expect(
        panel.getByRole('button', { name: 'Marks (0)', exact: true }),
      ).toBeVisible();
    });
    test('suppressing the focused Mark moves focus to Show echoes', async ({
      page,
    }) => {
      const panel = page.locator('#transcript-panel');
      const echo = makeLine(1);
      await publishLines(page, [makeLine(0), echo, makeLine(2)]);
      await panel.getByRole('button', { name: 'Mark line at 0:24' }).focus();
      await page.evaluate((snapshot) => window.liveTest.publish(snapshot), {
        sources: { ...both, echoes: [{ ...echo, kept: false }] },
        transcript: [makeLine(0), makeLine(2)],
      });
      await expect(
        panel.getByRole('button', { name: 'Show 1 likely echo line' }),
      ).toBeFocused();
      await page.keyboard.press('Enter');
      const restore = panel.getByRole('button', { name: 'It was me' });
      await restore.press('Enter');
      await expect
        .poll(() => page.evaluate(() => window.captureTest.echoAnswers))
        .toEqual([{ id: echo.id, keep: true }]);
      const search = panel.getByRole('searchbox');
      await search.focus();
      await page.evaluate((snapshot) => window.liveTest.publish(snapshot), {
        sources: { ...both, echoes: [{ ...echo, kept: true }] },
        transcript: [makeLine(0), makeLine(2)],
      });
      await expect(
        panel.getByRole('button', { name: 'Mark line at 0:24' }),
      ).toBeAttached();
      await expect(search).toBeFocused();
    });
    test('a press shows at once, and a refused one is taken back and explained', async ({
      page,
    }) => {
      await publishLines(page, [makeLine(0, 'Orchard plan.'), makeLine(1)]);
      const panel = page.locator('#transcript-panel');
      const mark = panel.getByRole('button', { name: 'Mark line at 0:12' });
      const count = (n: number) =>
        panel.getByRole('button', { name: `Marks (${n})`, exact: true });
      const alert = page.getByRole('alert');
      const refusal = 'That line is no longer in this session.';
      // Rust has not answered yet.
      await page.evaluate((message) => {
        window.captureTest.holdMarks();
        window.captureTest.refuseNextMark(message);
      }, refusal);
      await mark.click();
      await expect(mark).toHaveAttribute('aria-pressed', 'true');
      await expect(count(1)).toBeVisible();
      await page.evaluate(() => window.captureTest.releaseMarks());
      await expect(alert).toHaveText(refusal);
      await expect(mark).toHaveAttribute('aria-pressed', 'false');
      await expect(count(0)).toBeVisible();

      // Trying again works and clears the message.
      await mark.click();
      await expect(alert).toHaveCount(0);
      await expect
        .poll(() => page.evaluate(() => window.liveTest.session().markedLines))
        .toEqual(['lt-0']);
      await expect(count(1)).toBeVisible();

      // A refused removal leaves the mark in the list.
      await page.evaluate(
        (message) => window.captureTest.refuseNextMark(message),
        refusal,
      );
      await count(1).click();
      const remove = panel.getByRole('button', { name: 'Remove mark at 0:12' });
      await remove.click();
      await expect(alert).toHaveText(refusal);
      await expect(count(1)).toBeVisible();
      await expect(mark).toHaveAttribute('aria-pressed', 'true');
    });
    test('quick presses end on the last one', async ({ page }) => {
      await publishLines(page, [makeLine(0), makeLine(1)]);
      const panel = page.locator('#transcript-panel');
      const mark = panel.getByRole('button', { name: 'Mark line at 0:12' });
      await page.evaluate(() => window.captureTest.holdMarks());
      for (const pressed of [true, false, true]) {
        await mark.click();
        await expect(mark).toHaveAttribute('aria-pressed', String(pressed));
      }
      // Record every state the button passes through while Rust catches up.
      await mark.evaluate((el) => {
        const seen: (string | null)[] = [];
        new MutationObserver(() =>
          seen.push(el.getAttribute('aria-pressed')),
        ).observe(el, { attributeFilter: ['aria-pressed'] });
        Object.assign(window, { seenPressed: seen });
        window.captureTest.releaseMarks();
      });
      await expect
        .poll(() =>
          page.evaluate(() =>
            window.captureTest.markRequests.map(({ marked }) => marked),
          ),
        )
        .toEqual([true, false, true]);
      await expect
        .poll(() => page.evaluate(() => window.liveTest.session().markedLines))
        .toEqual(['lt-0']);
      await expect(mark).toHaveAttribute('aria-pressed', 'true');
      expect(
        await page.evaluate(
          () => (window as unknown as { seenPressed: string[] }).seenPressed,
        ),
      ).toEqual([]);
    });
    test('the marks shown are the ones Rust holds', async ({ page }) => {
      await publishLines(page, [makeLine(0), makeLine(1, 'Orchard plan.')]);
      const panel = page.locator('#transcript-panel');
      const mark = panel.getByRole('button', { name: 'Mark line at 0:24' });
      await page.evaluate(() =>
        window.liveTest.publish({ markedLines: ['lt-1'] }),
      );
      await expect(mark).toHaveAttribute('aria-pressed', 'true');
      await panel.getByRole('button', { name: 'Marks (1)' }).click();
      await expect(
        panel.getByRole('region', { name: 'Marked lines' }),
      ).toContainText('Orchard plan.');
      await page.evaluate(() => window.liveTest.publish({ markedLines: [] }));
      await expect(mark).toHaveAttribute('aria-pressed', 'false');
      await expect(
        panel.getByRole('button', { name: 'Marks (0)' }),
      ).toBeVisible();
    });
    test('a press still waiting when the session ends leaves nothing behind', async ({
      page,
    }) => {
      const lines = [makeLine(0), makeLine(1)];
      await publishLines(page, lines);
      const panel = page.locator('#transcript-panel');
      const mark = panel.getByRole('button', { name: 'Mark line at 0:12' });
      await page.evaluate(() => window.captureTest.holdMarks());
      await mark.click();
      await expect(mark).toHaveAttribute('aria-pressed', 'true');
      await page.evaluate(() => window.liveTest.publish({ status: 'ended' }));
      await expect(mark).toHaveCount(0);
      await page.evaluate(async () => {
        window.captureTest.releaseMarks();
        await window.liveTest.publish({ status: 'running' });
      });
      await page.getByRole('tab', { name: /Transcript/i }).click();
      await publishLines(page, [...lines, makeLine(2)]);
      await expect(panel.locator('#transcript-line-lt-2')).toBeAttached();
      await expect(mark).toHaveAttribute('aria-pressed', 'false');
      await expect(page.getByRole('alert')).toHaveCount(0);
    });
    for (const visible of [true, false]) {
      test(
        'restored Mark centre ' +
          (visible ? 'inside' : 'outside') +
          ' the bottom edge',
        async ({ page }) => {
          const panel = page.locator('#transcript-panel');
          const lines = Array.from({ length: 40 }, (_, i) => makeLine(i * 2));
          const echo = makeLine(39, 'Yes.');
          const publish = (kept: boolean) =>
            page.evaluate((snapshot) => window.liveTest.publish(snapshot), {
              sources: {
                ...both,
                echoes: [
                  { ...echo, kept },
                  { ...makeLine(81), kept: false },
                ],
              },
              transcript: lines,
            });
          // Measure the restored layout first. Leave a second echo so the toggle stays.
          await publish(true);
          const row = panel.locator('#transcript-line-lt-39');
          const mark = row.locator('.transcript-mark');
          const top = await mark.evaluate((el, visible) => {
            const scroller = el.closest('#transcript-panel')!;
            const box = el.getBoundingClientRect();
            return (
              scroller.scrollTop +
              box.bottom -
              scroller.getBoundingClientRect().bottom -
              (visible ? 9 : box.height / 2 + 3)
            );
          }, visible);
          await publish(false);
          await panel
            .getByRole('button', { name: 'Show 2 likely echo lines' })
            .click();
          const restore = row.getByRole('button', { name: 'It was me' });
          await restore.scrollIntoViewIfNeeded();
          await restore.press('Enter');
          await expect
            .poll(() => page.evaluate(() => window.captureTest.echoAnswers))
            .toEqual([{ id: echo.id, keep: true }]);
          await panel.evaluate((el, top) => {
            el.scrollIntoView({ block: 'end' });
            el.scrollTop = top;
          }, top);
          await publish(true);
          const clipped = await mark.evaluate((el) => {
            const rect = el.getBoundingClientRect();
            return {
              height: rect.height,
              px:
                rect.bottom -
                el.closest('#transcript-panel')!.getBoundingClientRect().bottom,
            };
          });
          if (visible) {
            expect(Math.abs(clipped.px - 9)).toBeLessThanOrEqual(1);
            await expect(mark).toBeFocused();
            await page.keyboard.press('Space');
            await expect(mark).toHaveAttribute('aria-pressed', 'true');
          } else {
            expect(clipped.px).toBeGreaterThan(clipped.height / 2);
            await expect(panel).toBeFocused();
          }
        },
      );
    }
    for (const restoring of [false, true]) {
      test(
        'reading older lines during ' +
          (restoring ? 'restoration' : 'suppression') +
          ' keeps the scroll position',
        async ({ page }) => {
          const panel = page.locator('#transcript-panel');
          const lines = Array.from({ length: 60 }, (_, i) => makeLine(i));
          const latest = makeLine(61);
          // Keep the toggle mounted so adding it cannot move the reading anchor.
          const hidden = { ...makeLine(63), kept: false };
          const publish = (
            transcript: Segment[],
            echoes: (Segment & { kept: boolean })[],
          ) =>
            page.evaluate((snapshot) => window.liveTest.publish(snapshot), {
              sources: { ...both, echoes },
              transcript,
            });
          if (restoring) {
            await publish(lines, [{ ...latest, kept: false }, hidden]);
            await panel
              .getByRole('button', { name: 'Show 2 likely echo lines' })
              .click();
            const restore = panel
              .locator('#transcript-line-lt-61')
              .getByRole('button', { name: 'It was me' });
            await restore.scrollIntoViewIfNeeded();
            await restore.press('Enter');
            await expect
              .poll(() => page.evaluate(() => window.captureTest.echoAnswers))
              .toEqual([{ id: latest.id, keep: true }]);
          } else {
            await publish([...lines, latest], [hidden]);
            await panel.locator('#transcript-line-lt-61 button').focus();
          }
          await panel.evaluate((el) => {
            el.scrollTop = Math.floor(el.scrollHeight / 2);
          });
          await expect(panel.locator('.transcript-jump-latest')).toBeVisible();
          const position = () =>
            panel.evaluate((el) => [el.scrollTop, window.scrollY]);
          const before = await position();
          if (restoring) {
            await publish(
              [...lines, makeLine(62)],
              [{ ...latest, kept: true }, hidden],
            );
            await expect(
              panel.locator('#transcript-line-lt-61 .transcript-mark'),
            ).toBeAttached();
          } else {
            await publish(lines, [hidden, { ...latest, kept: false }]);
            await expect(
              panel.getByRole('button', { name: 'Show 2 likely echo lines' }),
            ).toBeAttached();
          }
          await expect(panel).toBeFocused();
          expect(await position()).toEqual(before);
        },
      );
    }
    test('the middle of a mark wins a collision with Jump to latest', async ({
      page,
    }) => {
      const { panel, trigger, list, lines } = await markThree(page);
      await publishLines(page, [
        ...lines,
        ...Array.from({ length: 50 }, (_, i) => makeLine(i + 3)),
      ]);
      await expect(panel.locator('#transcript-line-lt-52')).toBeAttached();
      await panel.evaluate((el) => {
        el.scrollTop = 0;
        el.scrollIntoView({ block: 'end' });
      });
      const latest = panel.locator('.transcript-jump-latest');
      await expect(latest).toBeVisible();
      await pressMouse(page, trigger);
      const entry = list.getByRole('button', { name: /Pots/ });
      await expect(entry).toBeVisible();
      // Reproduce the overlap at either viewport without changing stacking
      // order. Use raw coordinates so Playwright cannot retry around it.
      const box = (await entry.boundingBox())!;
      const x = box.x + box.width / 2;
      const y = box.y + box.height / 2;
      await latest.evaluate(
        (el, { x, y }) => {
          const rect = el.getBoundingClientRect();
          el.style.transform =
            'translate(' +
            (x - rect.x - rect.width / 2) +
            'px,' +
            (y - rect.y - rect.height / 2) +
            'px)';
        },
        { x, y },
      );
      await expect(latest).toBeInViewport();
      await page.mouse.move(x, y);
      await page.mouse.down();
      await page.mouse.up();
      await expect(panel.locator('#transcript-line-lt-1')).toBeFocused();
    });

    test('trimming a jump target recovers focus only from that line', async ({
      page,
    }) => {
      const { panel, trigger, list, lines } = await markThree(page);
      await pressMouse(page, trigger);
      await pressMouse(page, list.getByRole('button', { name: /Pots/ }));
      await expect(panel.locator('#transcript-line-lt-1')).toBeFocused();
      await publishLines(page, [lines[0], lines[2]]);
      await expect(panel).toBeFocused();
      await pressMouse(page, trigger);
      await pressMouse(page, list.getByRole('button', { name: /Valve/ }));
      const search = panel.getByRole('searchbox');
      await search.focus();
      await publishLines(page, [lines[0]]);
      await expect(panel.locator('#transcript-line-lt-2')).toHaveCount(0);
      await expect(search).toBeFocused();
    });

    test('mouse removal leaves the next jump clickable', async ({ page }) => {
      const { panel, trigger, list } = await markThree(page);
      await pressMouse(page, trigger);
      await pressMouse(
        page,
        list.getByRole('button', { name: 'Remove mark at 0:12' }),
      );
      await pressMouse(page, list.getByRole('button', { name: /Pots/ }));
      await expect(panel.locator('#transcript-line-lt-1')).toBeFocused();
      await expect(list).toBeHidden();
    });

    test('trim follows the focused row and session end returns to the panel', async ({
      page,
    }) => {
      const { panel, trigger, list, lines } = await markThree(page);
      await pressMouse(page, trigger);
      await list.getByRole('button', { name: /Pots/ }).focus();
      await publishLines(page, [lines[0], lines[2]]);
      await expect(list.getByRole('button', { name: /Valve/ })).toBeFocused();
      await publishLines(page, [lines[0]]);
      await expect(list.getByRole('button', { name: /Orchard/ })).toBeFocused();
      await publishLines(page, []);
      await expect(trigger).toBeFocused();
      await publishLines(page, lines);
      await pressMouse(
        page,
        panel.getByRole('button', { name: 'Mark line at 0:12' }),
      );
      await pressMouse(page, trigger);
      await list.getByRole('button', { name: /Orchard/ }).focus();
      await page.evaluate(() => window.liveTest.publish({ status: 'ended' }));
      await expect(panel).toBeFocused();
    });

    test('Escape after mouse open dismisses marks before search', async ({
      page,
    }) => {
      const { panel, trigger, list, lines } = await markThree(page);
      const search = panel.getByRole('searchbox');
      await search.fill('delivery');
      await pressMouse(page, trigger);
      await expect(list).toBeVisible();
      await page.keyboard.press('Escape');
      await expect(list).toBeHidden();
      await expect(trigger).toBeFocused();
      await pressMouse(page, trigger);
      await search.focus();
      await publishLines(page, lines.slice(1));
      await expect(search).toBeFocused();
      await expect(list).toBeVisible();
      await page.keyboard.press('Escape');
      await expect(search).toHaveValue('delivery');
      await search.press('Escape');
      await expect(search).toHaveValue('');
    });

    test('zoomed search leaves room to scroll and press the last mark', async ({
      page,
    }) => {
      const { panel, trigger, list } = await markThree(page);
      await panel.getByRole('searchbox').fill('delivery');
      // Effective CSS viewport at 200% page zoom.
      await page.setViewportSize({ width: width / 2, height: 422 });
      await pressMouse(page, trigger);
      await expect(list).toBeInViewport({ ratio: 0.98 });
      const last = list.getByRole('button', { name: /Valve/ });
      await last.scrollIntoViewIfNeeded();
      await expect(last).toBeInViewport({ ratio: 0.98 });
      await pressMouse(page, last);
      await expect(panel.locator('#transcript-line-lt-2')).toBeFocused();
    });
    test('toggle during search, return to two lines a minute apart, remove and follow live', async ({
      page,
    }) => {
      const lines = Array.from({ length: 32 }, (_, i) => makeLine(i));
      lines[1] = makeLine(1, 'The orchard delivery is Tuesday.');
      lines[6] = makeLine(6, 'The pots arrive next week.');
      await publishLines(page, lines);
      const panel = page.locator('#transcript-panel');
      const search = panel.getByRole('searchbox');
      const first = panel.locator('#transcript-line-lt-1');
      const second = panel.locator('#transcript-line-lt-6');
      const mark = first.getByRole('button', { name: 'Mark line at 0:24' });
      const list = panel.getByRole('region', { name: 'Marked lines' });
      const marks = (n: number) =>
        panel.getByRole('button', { name: 'Marks (' + n + ')', exact: true });
      await search.fill('orchard');
      await expect(first.locator('mark')).toHaveText('orchard');
      await mark.focus();
      for (const pressed of [true, false, true]) {
        await page.keyboard.press('Space');
        await expect(mark).toBeFocused();
        await expect(mark).toHaveAttribute('aria-pressed', String(pressed));
        await expect(marks(Number(pressed))).toBeVisible();
        await expect(search).toHaveValue('orchard');
      }
      await search.fill('pots');
      await second.getByRole('button', { name: 'Mark line at 1:24' }).click();
      await expect(marks(2)).toBeVisible();
      await panel.getByRole('button', { name: 'Back to live' }).click();
      await marks(2).click();
      await expect(list).toContainText(
        'Marks are kept if this meeting is saved.',
      );
      await list.getByRole('button', { name: /orchard delivery/ }).click();
      await expect(first).toBeFocused();
      await expect(first).toBeInViewport();
      await expect(list).toBeHidden();
      await marks(2).click();
      await list.getByRole('button', { name: /pots arrive/ }).click();
      await expect(second).toBeFocused();
      await expect(second).toBeInViewport();
      await marks(2).click();
      await list
        .getByRole('button', { name: 'Remove mark at 0:24' })
        .press('Enter');
      await expect(
        list.getByRole('button', { name: /pots arrive/ }),
      ).toBeFocused();
      await expect(mark).toHaveAttribute('aria-pressed', 'false');
      await expect(list).not.toContainText('orchard delivery');
      await expect(list).toContainText('pots arrive');
      await page.keyboard.press('Escape');
      await panel.getByRole('button', { name: 'Back to live' }).click();
      await publishLines(page, [...lines, makeLine(32)]);
      await expect(panel.locator('#transcript-line-lt-32')).toBeInViewport();
      expect(
        await panel.evaluate((el) => el.scrollWidth - el.clientWidth),
      ).toBeLessThanOrEqual(1);
    });
    test('visible jumps stay still, removed lines and restarted sessions lose marks', async ({
      page,
    }) => {
      const lines = [
        makeLine(0, 'Orchard plan.'),
        { ...makeLine(1), partial: true },
      ];
      await publishLines(page, lines);
      const panel = page.locator('#transcript-panel');
      const mark = panel.getByRole('button', { name: 'Mark line at 0:12' });
      await expect(panel.locator('#transcript-line-lt-1 button')).toHaveCount(
        0,
      );
      await mark.click();
      const trigger = panel.getByRole('button', {
        name: 'Marks (1)',
        exact: true,
      });
      await trigger.click();
      const scroll = () =>
        panel.evaluate((el) => [window.scrollY, el.scrollTop]);
      const before = await scroll();
      await panel.getByRole('button', { name: /Orchard plan/ }).click();
      await expect(panel.locator('#transcript-line-lt-0')).toBeFocused();
      expect(await scroll()).toEqual(before);
      await trigger.click();
      await publishLines(page, []);
      await expect(
        panel.getByRole('button', { name: 'Marks (0)', exact: true }),
      ).toBeVisible();
      await expect(
        panel.getByRole('button', { name: /Orchard plan/ }),
      ).toHaveCount(0);
      await publishLines(page, lines);
      await expect(mark).toHaveAttribute('aria-pressed', 'false');
      await page.keyboard.press('Escape');
      await mark.click();
      await expect(trigger).toBeVisible();
      await page.evaluate(async () => {
        await window.liveTest.publish({ status: 'ended' });
        await window.liveTest.publish({ status: 'running' });
      });
      await page.getByRole('tab', { name: /Transcript/i }).click();
      await expect(mark).toHaveAttribute('aria-pressed', 'false');
      await expect(
        panel.getByRole('button', { name: 'Marks (0)', exact: true }),
      ).toBeVisible();
    });
  });
}

test('Enter held on a mark marks once, and held on Remove takes off one and stays in the list', async ({
  page,
}) => {
  await openLiveTranscript(page, 1440);
  const { panel, trigger, list } = await markThree(page);
  await trigger.click();
  await list
    .getByRole('button', { name: /^Remove mark/ })
    .first()
    .focus();
  await holdKey(page);
  await expect(trigger).toContainText('Marks (2)');
  await expect(list).toBeVisible();
  await expect(list.locator(':focus')).toHaveCount(1);
  await page.keyboard.press('Escape');
  const mark = panel.getByRole('button', { name: /^Mark line at/ }).first();
  await expect(mark).toHaveAttribute('aria-pressed', 'false');
  await mark.focus();
  await holdKey(page);
  await expect(mark).toHaveAttribute('aria-pressed', 'true');
});

test('a double click on Remove in the live marks takes off one', async ({
  page,
}) => {
  await openLiveTranscript(page, 1440);
  const { trigger, list } = await markThree(page);
  await trigger.click();
  await doubleClickInPlace(
    page,
    list.getByRole('button', { name: /^Remove mark/ }).first(),
  );
  await page.waitForTimeout(650);
  await expect(trigger).toContainText('Marks (2)');
});
