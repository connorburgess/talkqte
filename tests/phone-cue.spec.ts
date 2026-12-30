import AxeBuilder from '@axe-core/playwright';
import { expect, test, type Locator, type Page } from '@playwright/test';

// The phone cue test page: one invented cue in the companion's card at phone
// size, served by the development server only (docs/mobile.md).
//
// These checks run in desktop browser engines with a phone-sized viewport and
// touch input. That is emulation, not a phone: it does not show a real
// browser's toolbars, a real notch or home indicator, a phone's own text
// setting, Google Meet beside the page, or what a phone does to a page it
// suspends. The suspension checks send the page the events a browser sends,
// against a clock the test holds.

test.use({ hasTouch: true, isMobile: true });

const PAGE = '/phone-cue.html';
const QUESTION = 'Who confirms the marquee before Friday?';
const SOURCE =
  '“We still need the marquee confirmed before Friday, and nobody has said they will do it.”';
const CUE_MS = 20_000;

const SIZES = [
  { name: '360 × 640 portrait', width: 360, height: 640 },
  { name: '390 × 844 portrait', width: 390, height: 844 },
  { name: '430 × 932 portrait', width: 430, height: 932 },
  { name: '844 × 390 landscape', width: 844, height: 390 },
  { name: '390 × 400 split screen', width: 390, height: 400 },
];

function parts(page: Page) {
  const card = page.getByRole('region', { name: 'Suggested question' });
  return {
    shell: page.getByRole('region', { name: 'Meeting companion' }),
    card,
    hold: card.getByRole('button', { name: 'Hold', exact: true }),
    held: card.getByRole('button', { name: 'Held', exact: true }),
    dismiss: card.getByRole('button', { name: 'Dismiss' }),
    empty: page.getByText('No cue right now.'),
    status: page.getByTestId('phone-cue-status'),
    said: page.getByRole('status'),
    state: (name: string) =>
      page
        .getByRole('group', { name: 'Cue state' })
        .getByRole('button', { name, exact: true }),
  };
}

async function box(target: Locator) {
  const found = await target.boundingBox();
  expect(found).not.toBeNull();
  return found!;
}

async function noSidewaysScroll(page: Page) {
  expect(
    await page.evaluate(() => {
      const root = document.documentElement;
      return root.scrollWidth - root.clientWidth;
    }),
  ).toBeLessThanOrEqual(0);
}

/** Every button on the page is a touch target of at least 44px each way. */
async function targetsAreLargeEnough(page: Page) {
  const sizes = await page.getByRole('button').evaluateAll((buttons) =>
    buttons.map((button) => {
      const rect = button.getBoundingClientRect();
      return {
        name: button.getAttribute('aria-label') ?? button.textContent,
        width: rect.width,
        height: rect.height,
      };
    }),
  );
  expect(sizes.length).toBeGreaterThanOrEqual(7);
  for (const size of sizes) {
    expect(size.width, `${size.name} width`).toBeGreaterThanOrEqual(44);
    expect(size.height, `${size.name} height`).toBeGreaterThanOrEqual(44);
  }
}

/** A clock the test holds: nothing passes unless the test says so. */
async function heldClock(page: Page) {
  await page.clock.install({ time: new Date('2026-03-03T10:00:00Z') });
  await page.goto(PAGE);
  await page.clock.pauseAt(new Date('2026-03-03T10:00:01Z'));
}

/** What a browser tells a page that is hidden, or put in its back-forward
 * cache, and then shown again. */
type Away = 'hidden' | 'cached' | 'cached without a visibility change';

async function leave(page: Page, how: Away) {
  await page.evaluate((how) => {
    if (how !== 'cached without a visibility change') {
      Object.defineProperty(document, 'visibilityState', {
        configurable: true,
        get: () => 'hidden',
      });
      document.dispatchEvent(new Event('visibilitychange'));
    }
    if (how !== 'hidden')
      window.dispatchEvent(
        new PageTransitionEvent('pagehide', { persisted: true }),
      );
  }, how);
}

/** Shows the page again. Reports whether a cue was drawn at the moment the
 * events had been handled, and which animations start from then on. */
async function comeBack(page: Page, how: Away) {
  return page.evaluate((how) => {
    const started: string[] = [];
    document.addEventListener('animationstart', (event) =>
      started.push(event.animationName),
    );
    (window as unknown as { startedSinceBack: string[] }).startedSinceBack =
      started;
    if (how !== 'hidden')
      window.dispatchEvent(
        new PageTransitionEvent('pageshow', { persisted: true }),
      );
    if (how !== 'cached without a visibility change') {
      Object.defineProperty(document, 'visibilityState', {
        configurable: true,
        get: () => 'visible',
      });
      document.dispatchEvent(new Event('visibilitychange'));
    }
    const card = document.querySelector('.cue-card');
    return !!card && getComputedStyle(card).visibility !== 'hidden';
  }, how);
}

/** The cue has finished arriving: its words have darkened and nothing on
 * the page is still moving. (Animations run in real time, not on the held
 * clock.) */
async function arrived(page: Page) {
  await expect
    .poll(() =>
      page.evaluate(
        () =>
          document
            .getAnimations()
            .filter((animation) => animation.playState === 'running').length,
      ),
    )
    .toBe(0);
}

const startedSinceBack = (page: Page) =>
  page.evaluate(
    () =>
      (window as unknown as { startedSinceBack: string[] }).startedSinceBack,
  );

for (const size of SIZES) {
  test(`the cue and its controls fit ${size.name}`, async ({ page }) => {
    await page.setViewportSize(size);
    await page.goto(PAGE);
    const { shell, card, hold, dismiss } = parts(page);

    // The whole companion is on the first screen, with nothing to scroll to.
    const frame = await box(shell);
    expect(frame.x).toBeGreaterThanOrEqual(0);
    expect(frame.y).toBeGreaterThanOrEqual(0);
    expect(frame.x + frame.width).toBeLessThanOrEqual(size.width);
    expect(frame.y + frame.height).toBeLessThanOrEqual(size.height);
    await expect(card.getByRole('heading', { name: QUESTION })).toBeInViewport({
      ratio: 1,
    });
    // The line it came from is there without pressing anything, and whole.
    const source = card.getByText(SOURCE);
    await expect(source).toBeInViewport({ ratio: 1 });
    expect(
      await source.evaluate((quote) => quote.scrollHeight - quote.clientHeight),
    ).toBeLessThanOrEqual(1);

    // Hold says Hold with no pointer on the card and no focus in it.
    await expect(hold.getByText('Hold')).toBeVisible();
    await expect(hold.getByText('Hold')).toHaveCSS('opacity', '1');

    await targetsAreLargeEnough(page);
    // Hold and Dismiss are separate targets: a thumb on one is not on both.
    const holdBox = await box(hold);
    const dismissBox = await box(dismiss);
    expect(dismissBox.y + dismissBox.height).toBeLessThanOrEqual(holdBox.y);
    await noSidewaysScroll(page);
  });
}

test('the card has Hold and Dismiss and no other control', async ({ page }) => {
  await page.goto(PAGE);
  const { card, state } = parts(page);
  for (const name of ['New', 'Held', 'Answered', 'Long text']) {
    await state(name).tap();
    await expect(card.getByRole('button')).toHaveCount(2);
    await expect(card.getByRole('link')).toHaveCount(0);
  }
  // The test controls are outside the card and say what they are.
  await expect(
    page.getByRole('heading', { name: 'Test controls', level: 1 }),
  ).toBeVisible();
  await expect(page.getByText('these are not part of the cue')).toBeVisible();
  expect(
    await state('New').evaluate((button) => !!button.closest('.cue-card')),
  ).toBe(false);
});

test('a tap holds the cue and it then outlasts its time', async ({ page }) => {
  await heldClock(page);
  const { card, hold, held, status, state } = parts(page);
  await hold.tap();
  await expect(held).toBeVisible();
  await expect(held.getByText('Held')).toBeVisible();
  await expect(status).toHaveText(
    'A held cue. It stays until it is dismissed.',
  );
  await expect(state('Held')).toHaveAttribute('aria-pressed', 'true');
  await page.clock.runFor(CUE_MS * 3);
  await expect(card.getByRole('heading', { name: QUESTION })).toBeVisible();
  // A second tap on a held cue changes nothing.
  // (Forced: the test tool will not tap a control marked as disabled.)
  await held.tap({ force: true });
  await expect(card.getByRole('heading', { name: QUESTION })).toBeVisible();
});

test('a tap dismisses the cue and it stays gone', async ({ page }) => {
  await heldClock(page);
  const { card, dismiss, empty, status, said } = parts(page);
  await expect(said).toHaveText(`You could ask: ${QUESTION}`);
  await dismiss.tap();
  await expect(card).toHaveCount(0);
  await expect(empty).toBeVisible();
  await expect(status).toHaveText('No cue. The last one was dismissed.');
  await expect(said).toHaveText('');
  await page.clock.runFor(CUE_MS * 3);
  await expect(card).toHaveCount(0);
});

test('an untouched cue goes when its time is up', async ({ page }) => {
  await heldClock(page);
  const { card, empty, status, state } = parts(page);
  await page.clock.runFor(CUE_MS - 1_000);
  await expect(card).toBeVisible();
  await page.clock.runFor(1_500);
  await expect(card).toHaveCount(0);
  await expect(empty).toBeVisible();
  await expect(status).toHaveText(
    'No cue. The last one expired and will not come back.',
  );
  await expect(state('Expired')).toHaveAttribute('aria-pressed', 'true');
  await page.clock.runFor(CUE_MS * 3);
  await expect(card).toHaveCount(0);
});

for (const how of [
  'hidden',
  'cached',
  'cached without a visibility change',
] as Away[]) {
  test(`a cue that expired while the page was ${how} does not come back`, async ({
    page,
  }) => {
    await heldClock(page);
    const { card, empty, status, said } = parts(page);
    await page.clock.runFor(5_000);
    await expect(card).toBeVisible();
    await arrived(page);

    await leave(page, how);
    // Nothing of the cue is drawn while the page is away, so the picture a
    // browser keeps of the page shows no cue.
    await expect(page.locator('.cue-card')).toHaveCSS('visibility', 'hidden');
    // A suspended page runs no timers: its time passes with none firing.
    await page.clock.setSystemTime(new Date('2026-03-03T10:05:00Z'));

    expect(await comeBack(page, how)).toBe(false);
    await expect(empty).toBeVisible();
    await expect(card).toHaveCount(0);
    await expect(status).toHaveText(
      'No cue. The last one expired and will not come back.',
    );
    await expect(said).toHaveText('');
    // It was not shown again even to leave, and nothing arrives later.
    await page.clock.runFor(CUE_MS * 3);
    await expect(card).toHaveCount(0);
    expect(await startedSinceBack(page)).toEqual([]);
  });
}

test('a cue with time left is still there on return, and does not arrive again', async ({
  page,
}) => {
  await heldClock(page);
  const { card, said } = parts(page);
  await page.clock.runFor(2_000);
  await arrived(page);
  await card.evaluate((element) => element.setAttribute('data-seen', ''));
  const before = await card.locator('.cue-track').getAttribute('style');

  await leave(page, 'cached');
  await page.clock.setSystemTime(new Date('2026-03-03T10:00:13Z'));
  await comeBack(page, 'cached');

  await expect(card).toBeVisible();
  // The same card, not a new one, with less of its time left.
  await expect(card).toHaveAttribute('data-seen', '');
  await expect(card.locator('.cue-track')).not.toHaveAttribute(
    'style',
    before!,
  );
  await expect(said).toHaveText(`You could ask: ${QUESTION}`);
  expect(await startedSinceBack(page)).toEqual([]);
  // Its time carries on from the clock, not from where the page stopped.
  await page.clock.runFor(8_500);
  await expect(card).toHaveCount(0);
});

test('a held cue is still there after a long time away', async ({ page }) => {
  await heldClock(page);
  const { card, hold, held } = parts(page);
  await hold.tap();
  await expect(held).toBeVisible();
  await arrived(page);
  await leave(page, 'cached');
  await page.clock.setSystemTime(new Date('2026-03-03T12:00:00Z'));
  await comeBack(page, 'cached');
  await expect(card.getByRole('heading', { name: QUESTION })).toBeVisible();
  expect(await startedSinceBack(page)).toEqual([]);
});

test('a later answer is quoted above the line the cue came from', async ({
  page,
}) => {
  await page.setViewportSize({ width: 390, height: 844 });
  await page.goto(PAGE);
  const { card, state, held } = parts(page);
  await state('Answered').tap();
  await expect(held).toBeVisible();
  const answer = card.getByText(
    '“Imre said he will confirm the marquee tomorrow morning.”',
  );
  const source = card.getByText(SOURCE);
  await expect(
    card.getByText('Answered later in the conversation'),
  ).toBeVisible();
  await expect(answer).toBeInViewport({ ratio: 1 });
  await expect(source).toBeInViewport({ ratio: 1 });
  expect((await box(answer)).y).toBeLessThan((await box(source)).y);
});

test('a long cue scrolls inside the card and keeps its controls', async ({
  page,
}) => {
  await page.setViewportSize({ width: 360, height: 640 });
  await page.goto(PAGE);
  const { shell, card, state, hold, dismiss } = parts(page);
  const frame = await box(shell);
  await state('Long text').tap();
  await expect(
    card.getByRole('heading', { name: /^Who confirms the marquee, the/ }),
  ).toBeInViewport({ ratio: 1 });
  // The card keeps the height it had for a short cue.
  expect((await box(shell)).height).toBe(frame.height);
  const end = card.getByText(/he has been told the day before\.”$/);
  await expect(end).not.toBeInViewport({ ratio: 1 });
  const dismissAt = await box(dismiss);
  await card.locator('.cue-scroll').evaluate((scroller) => {
    scroller.scrollTop = scroller.scrollHeight;
  });
  await expect(end).toBeInViewport({ ratio: 1 });
  // Dismiss has not moved, and Hold is still within reach above.
  expect(await box(dismiss)).toEqual(dismissAt);
  await card.locator('.cue-scroll').evaluate((scroller) => {
    scroller.scrollTop = 0;
  });
  await hold.tap();
  await expect(card.getByRole('button', { name: 'Held' })).toBeVisible();
  await targetsAreLargeEnough(page);
  await noSidewaysScroll(page);
});

for (const size of [SIZES[0], SIZES[1], SIZES[3]]) {
  test(`text at 200% stays readable at ${size.name}`, async ({ page }) => {
    await page.setViewportSize(size);
    await page.goto(PAGE);
    const { card, hold } = parts(page);
    const heading = card.getByRole('heading', { name: QUESTION });
    const before = await heading.evaluate((element) =>
      parseFloat(getComputedStyle(element).fontSize),
    );
    // A text setting of 200%, as a browser applies one to a page.
    await page.evaluate(() => {
      document.documentElement.style.fontSize = '200%';
    });
    // The cue, its labels and the line it came from are all twice the size.
    expect(
      await heading.evaluate((element) =>
        parseFloat(getComputedStyle(element).fontSize),
      ),
    ).toBe(before * 2);
    for (const text of ['You could ask', 'From this conversation', SOURCE])
      expect(
        await card
          .getByText(text)
          .evaluate((element) =>
            parseFloat(getComputedStyle(element).fontSize),
          ),
      ).toBeGreaterThanOrEqual(24);
    // No word is cut off at the side of the card.
    const edges = await card.evaluate((element) => {
      const scroller = element.querySelector('.cue-scroll')!;
      const inside = scroller.getBoundingClientRect();
      return [...scroller.querySelectorAll('h2, .cue-lead, .cue-source *')]
        .map((text) => text.getBoundingClientRect())
        .filter((rect) => rect.width > 0)
        .every(
          (rect) =>
            rect.left >= inside.left - 1 && rect.right <= inside.right + 1,
        );
    });
    expect(edges).toBe(true);
    expect(
      await card
        .locator('.cue-scroll')
        .evaluate((scroller) => scroller.scrollWidth - scroller.clientWidth),
    ).toBeLessThanOrEqual(0);
    // What no longer fits is reached by scrolling the card, not lost.
    await card.locator('.cue-scroll').evaluate((scroller) => {
      scroller.scrollTop = scroller.scrollHeight;
    });
    await expect(card.getByText(SOURCE)).toBeInViewport();
    await expect(hold.getByText('Hold')).toHaveCSS('opacity', '1');
    await targetsAreLargeEnough(page);
    await noSidewaysScroll(page);
  });
}

test('the page zoomed to 200% has no sideways scroll', async ({ page }) => {
  // A 360px-wide screen zoomed to 200% lays out as one 180px wide.
  await page.setViewportSize({ width: 180, height: 320 });
  await page.goto(PAGE);
  const { card, state } = parts(page);
  await expect(card.getByRole('heading', { name: QUESTION })).toBeInViewport();
  await targetsAreLargeEnough(page);
  await noSidewaysScroll(page);
  await state('Long text').tap();
  await noSidewaysScroll(page);
});

test('the notch, the corners and the home indicator are left clear', async ({
  page,
}) => {
  // Stands in for a device's insets through the page's own names for them;
  // the browser's own safe-area values are not exercised here.
  const insets = (values: Record<string, string>) =>
    page.locator('.phone-cue-page').evaluate((element, values) => {
      for (const [side, value] of Object.entries(values))
        (element as HTMLElement).style.setProperty(
          `--phone-cue-${side}`,
          value,
        );
    }, values);
  const { shell } = parts(page);
  const controls = page.locator('.phone-cue-controls');

  await page.setViewportSize({ width: 390, height: 844 });
  await page.goto(PAGE);
  await insets({ top: '47px', bottom: '34px' });
  expect((await box(shell)).y).toBeGreaterThanOrEqual(47);
  const pageHeight = await page.evaluate(
    () => document.documentElement.scrollHeight,
  );
  const foot = await controls.evaluate(
    (element) => element.getBoundingClientRect().bottom + window.scrollY,
  );
  expect(foot).toBeLessThanOrEqual(pageHeight - 34);

  await page.setViewportSize({ width: 844, height: 390 });
  await insets({ top: '0px', bottom: '21px', left: '47px', right: '47px' });
  const left = await box(shell);
  const right = await box(controls);
  expect(left.x).toBeGreaterThanOrEqual(47);
  expect(right.x + right.width).toBeLessThanOrEqual(844 - 47);
  expect(left.y + left.height).toBeLessThanOrEqual(390 - 21);
  await noSidewaysScroll(page);
});

test('with reduced motion nothing moves and the time line steps', async ({
  page,
}) => {
  await page.emulateMedia({ reducedMotion: 'reduce' });
  await heldClock(page);
  const { card, dismiss, state, empty } = parts(page);
  const moving = () =>
    page.evaluate(
      () =>
        document
          .getAnimations()
          .filter((animation) => animation.playState === 'running').length,
    );
  expect(await moving()).toBe(0);
  // 14 of 20 seconds left is shown as three quarters.
  await page.clock.runFor(5_000);
  await expect(card.locator('.cue-track')).toHaveAttribute(
    'style',
    /--left:\s*0\.75/,
  );
  await state('Answered').tap();
  expect(await moving()).toBe(0);
  await expect(
    card.getByText('“Imre said he will confirm the marquee tomorrow morning.”'),
  ).toBeVisible();
  // A dismissed cue is gone at once, with no fold.
  await dismiss.tap();
  await expect(empty).toBeVisible();
  expect(await page.locator('.cue-card').count()).toBe(0);
});

test('the page reaches nothing but its own files', async ({ page }) => {
  const requests: string[] = [];
  page.on('request', (request) => requests.push(request.url()));
  page.on('websocket', (socket) => requests.push(socket.url()));
  await page.goto(PAGE);
  const { hold, held, dismiss, empty, state } = parts(page);
  await hold.tap();
  await expect(held).toBeVisible();
  await dismiss.tap();
  await expect(empty).toBeVisible();
  await state('Answered').tap();
  await state('Expired').tap();

  const origin = new URL(page.url()).origin;
  expect(requests.length).toBeGreaterThan(0);
  for (const url of requests) {
    // The development server and its own reload socket, nothing else.
    expect(new URL(url).host, url).toBe(new URL(origin).host);
    // Not the app, its bridge to the desktop shell, or the Tauri API.
    expect(url, url).not.toMatch(/App\.tsx|\/lib\/bridge|@tauri-apps|tauri/i);
  }
  expect(
    await page.evaluate(
      () => '__TAURI_INTERNALS__' in window || '__TAURI__' in window,
    ),
  ).toBe(false);
});

test('the page has no accessibility violations axe can find', async ({
  page,
}) => {
  await page.setViewportSize({ width: 390, height: 844 });
  await page.emulateMedia({ reducedMotion: 'reduce' });
  await page.goto(PAGE);
  const { state, empty } = parts(page);
  for (const name of ['New', 'Answered', 'Long text', 'Expired']) {
    await state(name).tap();
    if (name === 'Expired') await expect(empty).toBeVisible();
    const results = await new AxeBuilder({ page }).analyze();
    expect(results.violations, name).toEqual([]);
  }
});
