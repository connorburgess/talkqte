// The agenda time check card (docs/agenda-time-check.md) in the call dock
// and the notebook, and its switch in Settings. Fictional stand-in only: the
// engine decides when the card shows (tested in Rust); these check what it
// looks like and says. No microphone, provider or network request.
import AxeBuilder from '@axe-core/playwright';
import { expect, test, type Locator, type Page } from '@playwright/test';
import type { Cue } from '../src/lib/types';
import { cue, standIn, startLive } from './fixtures/stand-in';

const openLines = [
  'Confirm the contract signoff window with the fictional supplier',
  'Agree who owns the pilot rota after the open day',
];
const timeCheck = cue({
  id: 'live:time-check',
  kind: 'Time check',
  question: '10 min left · 2 of 4 focus lines not raised yet',
  evidence: openLines.join(' · '),
  sourceId: '',
  aboutFocus: true,
});

async function show(page: Page, value: Cue) {
  await page.evaluate((next) => window.liveTest.setCue(next), value);
  const card = page.getByRole('region', { name: 'Suggested question' });
  await expect(card.getByRole('heading')).toHaveText(value.question);
  return card;
}

/** The open lines sit on one line, cut with an ellipsis. */
async function expectOneLine(lines: Locator) {
  const box = await lines.evaluate((element) => ({
    cut: element.scrollWidth > element.clientWidth,
    lineHeight: parseFloat(getComputedStyle(element).lineHeight),
    height: element.getBoundingClientRect().height,
    overflow: getComputedStyle(element).textOverflow,
  }));
  expect(box.cut).toBe(true);
  expect(box.overflow).toBe('ellipsis');
  expect(box.height).toBeLessThanOrEqual(box.lineHeight + 1);
}

test('in the call dock the time check is a standard card: lead, statement, one line of open focus, Hold and Dismiss', async ({
  page,
}) => {
  await page.emulateMedia({ reducedMotion: 'reduce' });
  await standIn(page, '/?window=cue');
  await startLive(page);
  // The native companion's cue window, standard text.
  await page.setViewportSize({ width: 320, height: 232 });
  const card = await show(page, timeCheck);
  await expect(card.getByText('Time check', { exact: true })).toBeInViewport({
    ratio: 1,
  });
  await expect(
    card.getByText('Still to raise · from your focus', { exact: true }),
  ).toBeInViewport({ ratio: 1 });
  const lines = card.locator('.cue-open-lines');
  await expect(lines).toHaveText(timeCheck.evidence);
  await expect(lines).toHaveAttribute('title', timeCheck.evidence);
  await expectOneLine(lines);
  // A countdown, Hold and Dismiss, as on every timed cue.
  await expect(card.locator('.cue-track')).toHaveCount(1);
  await expect(card.getByRole('button')).toHaveCount(2);
  // The card shows everything without scrolling, and holding it moves
  // nothing.
  const scroll = await card
    .locator('.cue-scroll')
    .evaluate((element) => element.scrollHeight <= element.clientHeight);
  expect(scroll).toBe(true);
  const before = await card.boundingBox();
  const held = await show(page, { ...timeCheck, held: true });
  await expect(held.getByRole('button', { name: 'Held' })).toBeVisible();
  expect(await held.boundingBox()).toEqual(before);
  // Same height as another kind of cue in the same window.
  const other = await show(
    page,
    cue({
      id: 'live:other',
      kind: 'Owner',
      question: 'Who will take the first draft?',
      evidence: 'Someone can take the first draft of the welcome guide.',
    }),
  );
  expect((await other.boundingBox())!.height).toBe(before!.height);
});

test('in the notebook the time check announces the open focus lines in full', async ({
  page,
}) => {
  await standIn(page, '/?live');
  await startLive(page);
  const card = await show(page, timeCheck);
  await expect(card).toContainText('Time check');
  await expect(
    page.getByRole('status', { name: 'Cue', exact: true }),
  ).toHaveText(
    `Time check: ${timeCheck.question}. Still to raise: ${openLines.join(' · ')}`,
  );
  await card.getByRole('button', { name: 'Dismiss', exact: true }).click();
  await expect(card).toHaveCount(0);
});

test('the time check is on by default in Settings and turns off and on', async ({
  page,
}) => {
  await standIn(page);
  await page.getByRole('button', { name: 'Settings', exact: true }).click();
  await page
    .getByRole('navigation', { name: 'Settings sections' })
    .getByRole('link', { name: 'Cues & companion', exact: true })
    .click();
  const name = 'Time check near the end of calendar meetings';
  const setting = page.getByRole('region', { name });
  const toggle = setting.getByRole('switch', { name });
  await expect(toggle).toBeChecked();
  await expect(toggle).toHaveAccessibleDescription(
    'Once per meeting, shows the time left when some focus lines have not been raised yet. Decided on this Mac; nothing is sent.',
  );
  const axe = await new AxeBuilder({ page })
    .include('section[aria-labelledby="time-check-title"]')
    .withTags(['wcag2a', 'wcag2aa', 'wcag21aa', 'wcag22aa'])
    .analyze();
  expect(axe.violations).toEqual([]);
  await toggle.focus();
  await page.keyboard.press('Space');
  await expect(toggle).not.toBeChecked();
  expect(await page.evaluate(() => window.liveTest.session().timeCheck)).toBe(
    false,
  );
  await page.keyboard.press('Space');
  await expect(toggle).toBeChecked();
});
