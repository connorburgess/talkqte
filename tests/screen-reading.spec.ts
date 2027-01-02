import AxeBuilder from '@axe-core/playwright';
import { expect, test, type Page } from '@playwright/test';
import type {
  ScreenReadingSetup,
  ScreenReadingState,
} from '../src/lib/screenReading';
import { doubleClickInPlace, holdKey } from './fixtures/held-keys';
import { standIn } from './fixtures/stand-in';
import type {} from './fixtures/native-screen-reading';
import type {} from './fixtures/native-screens';

// Reading the meeting window: the setting, a call and the words before one,
// against a stand-in that refuses what the contract refuses. No window is
// read, macOS is asked nothing, and every word is made up.

type Setup = Partial<ScreenReadingSetup>;
const reads: Setup = { on: true, access: 'granted' };
/** Past the time in which a second press is taken for the first. */
const pause = (page: Page) => page.waitForTimeout(650);

async function open(page: Page, setup: Setup = {}, path = '/') {
  await page.addInitScript((setup) => {
    (window as unknown as Record<string, unknown>).standInScreenReading = setup;
  }, setup);
  await standIn(page, path);
}
const section = (page: Page) =>
  page.getByRole('region', { name: 'Read the meeting window' });
const allow = (page: Page) =>
  section(page).getByRole('button', { name: 'Allow', exact: true });
const toggle = (page: Page) =>
  section(page).getByRole('switch', { name: 'Read the meeting window' });
const needsAccess = (page: Page) =>
  section(page).getByText('macOS doesn’t allow it yet.');
async function settings(page: Page, setup: Setup = {}, path = '/') {
  await open(page, setup, path);
  await showSettings(page);
}
async function showSettings(page: Page) {
  await page.getByRole('button', { name: 'Settings', exact: true }).click();
  await page
    .getByRole('navigation', { name: 'Settings sections' })
    .getByRole('link', { name: 'Capture & prompts', exact: true })
    .click();
  await expect(
    page.getByRole('heading', { name: 'Check what Google Meet shows' }),
  ).toBeVisible();
}
/** Everything asked for but the setting itself. */
const changes = (page: Page) =>
  page.evaluate(() =>
    window.screenReadingTest.calls.filter(
      ({ command }) => command !== 'screen_reading_status',
    ),
  );
const asked = (page: Page) =>
  page.evaluate(() => window.screenReadingTest.asked());
const state = (page: Page, next: ScreenReadingState | undefined) =>
  page.evaluate((next) => window.screenReadingTest.state(next), next);

const line = (page: Page) =>
  page.getByRole('group', { name: 'Meeting window', exact: true });
const turnOff = (page: Page) =>
  line(page).getByRole('button', { name: 'Turn off for this session' });
const keep = (page: Page, count: number) =>
  page.evaluate(
    (count) =>
      window.screensTest.set(
        Array.from({ length: count }, (_, n) => ({
          id: String(n + 1).padStart(32, '0'),
          atMs: (n + 1) * 60_000,
          text: `Fictional timeline ${n + 1}: survey 3 March`,
        })),
      ),
    count,
  );
async function call(page: Page, setup: Setup = reads) {
  await open(page, setup);
  await page.evaluate(() => window.liveTest.start());
  await page.evaluate(() =>
    window.liveTest.say('The survey date is on the slide.'),
  );
  await page.getByRole('tab', { name: 'Ask', exact: true }).click();
  await expect(page.locator('#ask-scope')).toBeVisible();
}

test('before a decision there is one button, and what it means is in view', async ({
  page,
}) => {
  await settings(page);
  await expect(section(page).getByRole('button')).toHaveText(['Allow']);
  await expect(toggle(page)).toHaveCount(0);
  for (const words of [
    'reads the text in the Google Meet or Zoom window on this Mac',
    'No picture is kept or sent.',
    'saved with the meeting, unencrypted',
    'only with a question you send',
    'Other people’s screens can need their consent; telling them is up to you.',
    'what is beside the call is read too: tabs at the side, a side panel or a second page.',
  ])
    await expect(section(page).getByText(words)).toBeVisible();
  await expect(section(page).getByText('chat and names')).toBeHidden();
  await expect(needsAccess(page)).toHaveCount(0);
  expect(await changes(page)).toEqual([]);
  const { violations } = await new AxeBuilder({ page })
    .include('section[aria-labelledby="screen-reading-title"]')
    .withTags(['wcag2a', 'wcag2aa', 'wcag21aa', 'wcag22aa'])
    .analyze();
  expect(violations).toEqual([]);
});

test('Allow asks macOS once, and says what to do until access is there', async ({
  page,
}) => {
  await settings(page);
  await allow(page).press('Enter');
  await expect(toggle(page)).toBeChecked();
  await expect(toggle(page)).toBeFocused();
  await expect(needsAccess(page)).toBeVisible();
  await expect(section(page).getByRole('status')).toContainText(
    'If macOS shows a message, answer that first. Then, in System Settings → Privacy & Security → Screen & System Audio Recording, turn on TalkQTE.',
  );
  await expect(section(page).getByRole('status')).toContainText(
    'Then quit and reopen TalkQTE.',
  );
  expect(await asked(page)).toBe(1);
  expect(await changes(page)).toEqual([
    { command: 'allow_screen_reading', args: {} },
  ]);
  // Back from System Settings, the words follow what macOS says now.
  await page.evaluate(() => {
    window.screenReadingTest.grant('granted');
    window.dispatchEvent(new Event('focus'));
  });
  await expect(needsAccess(page)).toHaveCount(0);
  await expect(toggle(page)).toBeChecked();
});

test('without access there is a way to System Settings, which only the person takes', async ({
  page,
}) => {
  await settings(page);
  const open = section(page).getByRole('button', {
    name: 'Open System Settings',
  });
  await expect(open).toHaveCount(0);
  // The button comes where Allow was: a double click must not press it.
  await doubleClickInPlace(page, allow(page));
  await expect(open).toBeVisible();
  await expect(section(page).getByRole('status')).toContainText(
    'If it isn’t in that list, press + below the list and add it',
  );
  await pause(page);
  expect(await changes(page)).toEqual([
    { command: 'allow_screen_reading', args: {} },
  ]);
  await open.click();
  await expect
    .poll(async () => (await changes(page)).map(({ command }) => command))
    .toEqual(['allow_screen_reading', 'open_screen_reading_settings']);
  expect(await asked(page)).toBe(1);
  await page.evaluate(() => window.screenReadingTest.failNext('No.'));
  await open.click();
  await expect(section(page).getByRole('alert')).toHaveText(
    'Could not open System Settings.',
  );
  await open.click();
  await expect(section(page).getByRole('alert')).toHaveCount(0);
  const { violations } = await new AxeBuilder({ page })
    .include('section[aria-labelledby="screen-reading-title"]')
    .withTags(['wcag2a', 'wcag2aa', 'wcag21aa', 'wcag22aa'])
    .analyze();
  expect(violations).toEqual([]);
  await toggle(page).click();
  await expect(open).toHaveCount(0);
  // On again without access, and gone once macOS gives it.
  await pause(page);
  await toggle(page).click();
  await expect(open).toBeVisible();
  await page.evaluate(() => {
    window.screenReadingTest.grant('granted');
    window.dispatchEvent(new Event('focus'));
  });
  await expect(open).toHaveCount(0);
  expect(await asked(page)).toBe(1);
});

test('access macOS already gives changes nothing until the press, which then only turns it on', async ({
  page,
}) => {
  await settings(page, { access: 'granted' });
  await expect(toggle(page)).toHaveCount(0);
  await allow(page).click();
  await expect(toggle(page)).toBeChecked();
  await expect(needsAccess(page)).toHaveCount(0);
  expect(await asked(page)).toBe(0);
});

for (const key of ['Enter', ' '])
  test(`a held or doubled ${key === ' ' ? 'Space' : key} on Allow does not turn it off again`, async ({
    page,
  }) => {
    await settings(page);
    await allow(page).focus();
    await page.keyboard.press(key);
    await expect(toggle(page)).toBeFocused();
    await page.keyboard.press(key);
    await pause(page);
    await expect(toggle(page)).toBeChecked();
    await page.reload();
    await page.waitForFunction(() => !!window.liveTest);
    await showSettings(page);
    await allow(page).focus();
    await holdKey(page, key);
    await expect(toggle(page)).toBeChecked();
    expect(await changes(page)).toHaveLength(1);
    // A press of its own still works.
    await pause(page);
    await toggle(page).focus();
    await page.keyboard.press(' ');
    await expect(toggle(page)).not.toBeChecked();
  });

test('the switch turns it off and on without asking macOS', async ({
  page,
}) => {
  await settings(page, reads);
  await expect(allow(page)).toHaveCount(0);
  await toggle(page).click();
  await expect(toggle(page)).not.toBeChecked();
  await pause(page);
  await toggle(page).click();
  await expect(toggle(page)).toBeChecked();
  expect((await changes(page)).map(({ args }) => args)).toEqual([
    { on: false },
    { on: true },
  ]);
  expect(await asked(page)).toBe(0);
  await expect(
    section(page).getByText('Starts with the next session.'),
  ).toHaveCount(0);
});

test('a refusal is said in its own words and changes nothing', async ({
  page,
}) => {
  await settings(page);
  await page.evaluate(() => window.liveTest.start());
  await allow(page).click();
  await expect(section(page).getByRole('alert')).toHaveText(
    'End the session or microphone check first.',
  );
  await expect(allow(page)).toBeEnabled();
  await expect(toggle(page)).toHaveCount(0);
  expect(await asked(page)).toBe(0);
});

test('during a session, on waits for the next one and off ends it now', async ({
  page,
}) => {
  await settings(page, { ...reads, on: false });
  await page.evaluate(() => window.liveTest.start());
  await toggle(page).click();
  await expect(
    section(page).getByText('Starts with the next session.'),
  ).toBeVisible();
  await state(page, 'reading');
  await pause(page);
  await toggle(page).click();
  await expect(toggle(page)).not.toBeChecked();
  await expect(
    section(page).getByText('Starts with the next session.'),
  ).toHaveCount(0);
  await expect
    .poll(() => page.evaluate(() => window.liveTest.session().screenReading))
    .toBe('stopped');
});

test('Reset settings goes back to Allow', async ({ page }) => {
  await settings(page, reads);
  await page
    .getByRole('navigation', { name: 'Settings sections' })
    .getByRole('link', { name: 'Privacy & setup', exact: true })
    .click();
  await page.getByRole('button', { name: 'Reset settings…' }).click();
  await pause(page);
  await page
    .getByRole('button', { name: 'Reset settings', exact: true })
    .click();
  await page
    .getByRole('navigation', { name: 'Settings sections' })
    .getByRole('link', { name: 'Capture & prompts', exact: true })
    .click();
  await expect(allow(page)).toBeVisible();
  await expect(toggle(page)).toHaveCount(0);
});

for (const [where, setup, path] of [
  ['where it is not supported', { supported: false }, '/'],
  ['in a lab run', {}, '/?lab'],
] as const)
  test(`the setting is not shown ${where}`, async ({ page }) => {
    await settings(page, setup, path);
    await expect
      .poll(() => page.evaluate(() => window.screenReadingTest.calls.length))
      .toBeGreaterThan(0);
    await expect(section(page)).toHaveCount(0);
  });

test('Details before a call has one sentence on it, only when it is on', async ({
  page,
}) => {
  const details = page.locator('.session-ready-details');
  const sentence = details.getByText(
    /the (meeting|Google Meet or Zoom) window/i,
  );
  await open(page, { access: 'granted' }, '/?live');
  await details.locator('summary').click();
  await expect(details).toContainText('Start');
  await expect(sentence).toHaveCount(0);
  await open(page, reads, '/?live');
  await details.locator('summary').click();
  await expect(sentence).toHaveText(
    /^TalkQTE also reads the text in the Google Meet or Zoom window on this Mac; no picture is kept or sent, and the text goes to .+ only with a question you send\.$/,
  );
  await open(page, { on: true }, '/?live');
  await details.locator('summary').click();
  await expect(sentence).toHaveText(
    'The meeting window won’t be read: macOS doesn’t allow it yet. See Settings → Capture & prompts.',
  );
});

test('a person who has not decided sees nothing about it during a call', async ({
  page,
}) => {
  // Even with access macOS gives for another reason.
  await call(page, { access: 'granted' });
  await expect(line(page)).toHaveCount(0);
  await expect(page.locator('main')).not.toContainText(
    /(meeting|Zoom) window/i,
  );
  expect(await changes(page)).toEqual([]);
  await open(page, { access: 'granted' }, '/?window=cue');
  await page.evaluate(() => window.liveTest.start());
  await expect(page.getByRole('button', { name: 'Pause cues' })).toBeVisible();
  await expect(page.locator('.companion-screen')).toHaveCount(0);
});

for (const width of [390, 1320])
  test(`Ask says what is read, with the count, at ${width}px`, async ({
    page,
  }) => {
    await page.setViewportSize({ width, height: 880 });
    await call(page);
    await expect(line(page)).toContainText(
      'No Google Meet or Zoom window found yet, so nothing is read.',
    );
    await state(page, 'reading');
    const words = 'Reading the meeting window on this Mac · ';
    await expect(line(page)).toContainText(`${words}no screens`);
    await keep(page, 1);
    await expect(line(page)).toContainText(/ · 1 screen(?!s)/);
    await keep(page, 3);
    await expect(line(page)).toContainText(`${words}3 screens`);
    // Beside the list, and never spoken into the call.
    const list = page.getByRole('region', { name: /^Text from shared/ });
    const [above, below] = [
      (await line(page).boundingBox())!,
      (await list.boundingBox())!,
    ];
    expect(below.y - (above.y + above.height)).toBeLessThan(40);
    expect(below.y).toBeGreaterThanOrEqual(above.y + above.height);
    await expect(line(page).getByRole('status')).toHaveText('');
    await expect(line(page).getByRole('alert')).toHaveCount(0);
    expect((await turnOff(page).boundingBox())!.height).toBeGreaterThanOrEqual(
      44,
    );
    expect(
      await page.evaluate(
        () => document.documentElement.scrollWidth <= window.innerWidth,
      ),
    ).toBe(true);
    const { violations } = await new AxeBuilder({ page })
      .include('.screen-reading-line')
      .withTags(['wcag2a', 'wcag2aa', 'wcag21aa', 'wcag22aa'])
      .analyze();
    expect(violations).toEqual([]);
  });

for (const [name, words, stops] of [
  [
    'looking',
    'No Google Meet or Zoom window found yet, so nothing is read.',
    true,
  ],
  [
    'unsure',
    'More than one window could be the meeting, so none is read.',
    true,
  ],
  [
    'noAccess',
    'macOS doesn’t allow reading the meeting window. See Settings → Capture & prompts.',
    false,
  ],
  [
    'failed',
    'Reading the meeting window failed, so it is off for this session.',
    false,
  ],
  ['stopped', 'The meeting window is no longer read in this session.', false],
] as const)
  test(`${name} is one plain line in Ask and nothing in the companion`, async ({
    page,
  }) => {
    await call(page);
    await state(page, name);
    await expect(line(page).locator('p').filter({ hasText: /./ })).toHaveText([
      words,
    ]);
    await expect(turnOff(page)).toHaveCount(stops ? 1 : 0);
    await expect(page.getByRole('alert')).toHaveCount(0);
    await expect(page.getByRole('dialog')).toHaveCount(0);
    await open(page, reads, '/?window=cue');
    await page.evaluate(() => window.liveTest.start());
    await state(page, 'reading');
    await expect(page.locator('.companion-screen')).toBeVisible();
    await state(page, name);
    await expect(page.locator('.companion-screen')).toHaveCount(0);
  });

test('turning it off acts once, says so once, and keeps what was read', async ({
  page,
}) => {
  await call(page);
  await state(page, 'reading');
  await keep(page, 2);
  await turnOff(page).focus();
  await holdKey(page);
  await expect(line(page).getByRole('status')).toHaveText(
    'The meeting window is no longer read in this session.',
  );
  await expect(
    page.getByText('The meeting window is no longer read in this session.'),
  ).toHaveCount(1);
  await expect(turnOff(page)).toHaveCount(0);
  await expect(line(page)).toBeFocused();
  expect(await changes(page)).toEqual([
    {
      command: 'stop_screen_reading',
      args: {
        session: await page.evaluate(() => window.liveTest.session().session),
      },
    },
  ]);
  await expect(
    page.getByRole('heading', { name: 'Text from shared screens (2)' }),
  ).toBeVisible();
  // Only this session: the setting stays, and the next one reads again.
  expect(await page.evaluate(() => window.screenReadingTest.setup().on)).toBe(
    true,
  );
  await page.evaluate(async () => {
    await window.liveTest.publish({ status: 'ended' });
    await window.liveTest.start();
    await window.liveTest.say('A second fictional call.');
    await window.screenReadingTest.state('reading');
  });
  await page.getByRole('tab', { name: 'Ask', exact: true }).click();
  await expect(turnOff(page)).toBeVisible();
});

test('a double click turns it off once and presses nothing below', async ({
  page,
}) => {
  await call(page);
  await state(page, 'reading');
  await keep(page, 2);
  await doubleClickInPlace(page, turnOff(page));
  await expect(turnOff(page)).toHaveCount(0);
  expect(await changes(page)).toHaveLength(1);
  await expect(page.getByRole('button', { name: 'Show text' })).toHaveAttribute(
    'aria-expanded',
    'false',
  );
});

test('turning it off is not held back by the press before it', async ({
  page,
}) => {
  await call(page);
  await keep(page, 1);
  await state(page, 'reading');
  // What was pressed goes, and Turn off is under the pointer at once.
  await page.getByRole('button', { name: 'Show text' }).click();
  await turnOff(page).click();
  await expect(turnOff(page)).toHaveCount(0);
});

test('a refused turn-off says so and can be tried again', async ({ page }) => {
  await call(page);
  await state(page, 'reading');
  await page.evaluate(() =>
    window.screenReadingTest.failNext('The reader did not answer.'),
  );
  await turnOff(page).click();
  await expect(line(page).getByRole('alert')).toHaveText(
    'Not turned off. The reader did not answer.',
  );
  await expect(line(page)).toContainText('Reading the meeting window');
  await pause(page);
  await turnOff(page).click();
  await expect(turnOff(page)).toHaveCount(0);
  await expect(line(page).getByRole('alert')).toHaveCount(0);
});

for (const next of ['noAccess', 'failed'] as const)
  test(`the keyboard stays on the line when its button goes by itself: ${next}`, async ({
    page,
  }) => {
    await call(page);
    await state(page, 'reading');
    await turnOff(page).focus();
    await state(page, next);
    await expect(turnOff(page)).toHaveCount(0);
    await expect(line(page)).toBeFocused();
    // Not when the person is elsewhere.
    await state(page, 'reading');
    const question = page.getByRole('textbox', { name: 'Your question' });
    await question.focus();
    await state(page, next);
    await expect(turnOff(page)).toHaveCount(0);
    await expect(question).toBeFocused();
  });

test('nothing is said about reading once the session has ended', async ({
  page,
}) => {
  await call(page);
  await state(page, 'reading');
  await expect(line(page)).toBeVisible();
  await page.evaluate(() => window.liveTest.publish({ status: 'ended' }));
  await page.getByRole('tab', { name: 'Ask', exact: true }).click();
  await expect(line(page)).toHaveCount(0);
});

for (const [bar, extra] of [
  ['the plain bar', {}],
  ['paused cues while recording', { cuesPaused: true, recordingAudio: true }],
  ['every control at once', { full: true }],
] as const)
  test(`the companion says Screen, moves nothing and gains no button: ${bar}`, async ({
    page,
  }) => {
    await page.setViewportSize({ width: 320, height: 76 });
    await open(page, reads, '/?window=cue');
    await page.evaluate(async (extra) => {
      await window.liveTest.start();
      const { full, ...rest } = extra as { full?: boolean };
      await window.liveTest.publish(rest);
      if (!full) return;
      await window.liveTest.publish({ autoStarted: true });
      await window.liveTest.setPreparedNotes({
        notes: 'Fictional notes',
        focus: [],
        priorNotes: [],
      } as never);
      await window.liveTest.setLiveList({
        phase: 'waiting',
        sections: ['topic'],
        items: [],
      } as never);
    }, extra);
    const layout = () =>
      page.evaluate(() =>
        [
          ...document.querySelectorAll(
            // "Live" under the glyphs gives way to this word.
            '.companion-shell, .companion-bar, .companion-bar button, .companion-capture, .companion-status strong:not(.companion-listening)',
          ),
        ].map((element) => {
          const { x, y, width, height } = element.getBoundingClientRect();
          return [element.className, ...[x, y, width, height].map(Math.round)];
        }),
      );
    await expect(
      page.getByRole('button', { name: 'Hide companion' }),
    ).toBeVisible();
    const before = await layout();
    await state(page, 'reading');
    const word = page.locator('.companion-screen');
    await expect(word).toBeVisible();
    await expect(word).toContainText('Reading the meeting window on this Mac');
    expect(await layout()).toEqual(before);
    // The whole word shows, clear of the glyphs above and inside the bar.
    const fit = await page.evaluate(() => {
      const box = (what: string) =>
        document.querySelector(what)!.getBoundingClientRect();
      const [word, status, glyph, shell] = [
        box('.companion-screen > span'),
        box('.companion-status'),
        box('.companion-capture'),
        box('.companion-shell'),
      ];
      return {
        room: status.right - word.right,
        under: word.top - glyph.bottom,
        inside: shell.bottom - word.bottom,
        scrolls:
          document.documentElement.scrollHeight > window.innerHeight ||
          document.documentElement.scrollWidth > window.innerWidth,
      };
    });
    expect(fit.room).toBeGreaterThanOrEqual(6);
    expect(fit.under).toBeGreaterThanOrEqual(0);
    expect(fit.inside).toBeGreaterThanOrEqual(4);
    expect(fit.scrolls).toBe(false);
  });
