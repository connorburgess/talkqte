// Meetings for AI apps: the switch in Settings and the tick box on a kept
// meeting. Fictional meetings on the native stand-in only: nothing is shared
// with any program here. What an AI app can then read, and that the companion
// may not call these commands, is tested in Rust.
import AxeBuilder from '@axe-core/playwright';
import { expect, test, type Page } from '@playwright/test';
import { readFileSync } from 'node:fs';
import { standIn } from './fixtures/stand-in';
import type {} from './fixtures/native-meeting-history';

test.use({ timezoneId: 'UTC' });

const PATH = '/Applications/TalkQTE.app/Contents/MacOS/talkqte';
const SWITCH = 'Let AI apps on this computer read meetings you share';
const TICK = 'AI apps can read this meeting';
const MARK = 'AI apps can read';

async function open(page: Page) {
  await standIn(page, '/');
  await page.evaluate(() => {
    const common = {
      durationMs: 600_000,
      sources: 'microphone' as const,
      notes: '',
      cues: [],
    };
    window.historyTest.add({
      ...common,
      title: 'Supplier call',
      startedAtMs: Date.UTC(2026, 10, 3, 9),
      transcript: [{ atMs: 1_000, text: 'Marlow ships on Thursday.' }],
    });
    window.historyTest.add({
      ...common,
      title: 'Garden rota',
      startedAtMs: Date.UTC(2026, 10, 2, 9),
      transcript: [{ atMs: 1_000, text: 'Odile waters on Friday.' }],
    });
  });
}

const section = (page: Page) => page.getByRole('region', { name: 'AI apps' });
const theSwitch = (page: Page) =>
  section(page).getByRole('switch', { name: SWITCH });
const entry = (page: Page) =>
  section(page).getByRole('textbox', {
    name: 'Entry for an AI app’s MCP settings',
  });
const copy = (page: Page) =>
  section(page).getByRole('button', { name: 'Copy entry' });
/** The quiet mark on a shared meeting, in the list and in its own view. */
const mark = (page: Page) =>
  page.locator('.history-tag').getByText(MARK, { exact: true });
const tick = (page: Page) => page.getByRole('checkbox', { name: TICK });
const row = (page: Page, title: string) =>
  page
    .getByRole('list', { name: 'Meetings' })
    .getByRole('button', { name: new RegExp(`^${title}`) });

async function settings(page: Page) {
  await page.getByRole('button', { name: 'Settings', exact: true }).click();
  await page
    .getByRole('navigation', { name: 'Settings sections' })
    .getByRole('link', { name: 'Meetings & storage', exact: true })
    .click();
  await expect(theSwitch(page)).toBeVisible();
}
async function meetings(page: Page) {
  await page.getByRole('button', { name: 'Meetings', exact: true }).click();
  await expect(row(page, 'Supplier call')).toBeVisible();
}
async function openMeeting(page: Page, title: string) {
  await meetings(page);
  await row(page, title).click();
  await expect(page.getByRole('heading', { name: title })).toBeVisible();
}
/** The specimen sheet's words, as a person reads them. */
const sheet = () =>
  readFileSync('docs/brand/meetings-for-ai-apps.html', 'utf8')
    .replace(/<[^>]+>/g, ' ')
    .replace(/\s+/g, ' ');
const calls = (page: Page, command: string) =>
  page.evaluate(
    (name) =>
      window.historyTest.calls
        .filter((call) => call.command === name)
        .map((call) => call.args),
    command,
  );

test('it is off until switched on, and a meeting shows nothing about it', async ({
  page,
}) => {
  await open(page);
  await settings(page);
  await expect(theSwitch(page)).not.toBeChecked();
  await expect(theSwitch(page)).toBeEnabled();
  // What turning it on means is said before it is turned on.
  for (const words of [
    'Off. When on, AI apps can read the saved meetings you share, one by one, and no others.',
    'Sharing is with every AI app or other program on this computer that is given TalkQTE’s entry, shown here once this is on, not with one app you choose.',
    'An AI app may send what it reads to its own AI provider, under your own account there.',
    'What was read cannot be taken back.',
    'Turning this off stops AI apps reading from their next request on.',
  ]) {
    await expect(section(page)).toContainText(words);
    // The sheet shows the same words.
    expect(sheet()).toContain(words);
  }
  await expect(theSwitch(page)).toHaveAccessibleDescription(
    /not with one app you choose.*cannot be taken back/,
  );
  await expect(entry(page)).toHaveCount(0);
  await expect(copy(page)).toHaveCount(0);
  await expect(section(page)).not.toContainText(PATH);
  await expect(section(page)).not.toContainText('MCP');

  await openMeeting(page, 'Supplier call');
  await expect(tick(page)).toHaveCount(0);
  await expect(mark(page)).toHaveCount(0);
  await page.getByRole('button', { name: 'Back to meetings' }).click();
  await expect(row(page, 'Garden rota')).toBeVisible();
  await expect(mark(page)).toHaveCount(0);
  expect(await calls(page, 'set_meetings_for_ai_apps')).toEqual([]);
  expect(await calls(page, 'set_kept_meeting_shared_with_ai_apps')).toEqual([]);
});

test('turning it on shows the count, the entry with this computer’s path, and Copy', async ({
  page,
}) => {
  await open(page);
  await page.evaluate(() => {
    const copied: string[] = [];
    Object.assign(window, { copied });
    Object.defineProperty(navigator, 'clipboard', {
      configurable: true,
      value: {
        writeText: async (text: string) => {
          copied.push(text);
        },
      },
    });
  });
  await settings(page);
  await theSwitch(page).check();
  await expect(theSwitch(page)).toBeChecked();
  await expect(section(page).getByRole('status').first()).toHaveText(
    `No meetings are shared yet. To share one, open it in Meetings and tick “${TICK}”.`,
  );
  // The term a person needs to find the place, and what it is.
  const where =
    'Add this entry yourself to the AI app’s list of MCP servers, the programs it may connect to. TalkQTE changes no other app’s settings.';
  await expect(section(page)).toContainText(where);
  expect(sheet()).toContain(where);
  const text = await entry(page).inputValue();
  expect(JSON.parse(text)).toEqual({
    mcpServers: { talkqte: { command: PATH, args: ['mcp'] } },
  });
  // It can be read and selected, and cannot be typed over.
  await expect(entry(page)).toHaveAttribute('readonly', '');

  await copy(page).click();
  await expect(section(page).getByRole('status').last()).toHaveText('Copied.');
  expect(await page.evaluate(() => (window as any).copied)).toEqual([text]);

  // Where to choose them.
  await section(page)
    .getByRole('button', { name: 'Choose in Meetings' })
    .click();
  await expect(row(page, 'Supplier call')).toBeVisible();

  const axe = async (include: string) =>
    (await new AxeBuilder({ page }).include(include).analyze()).violations;
  await settings(page);
  expect(await axe('#settings-meetings')).toEqual([]);
});

test('where copying is blocked the entry is selected to copy by hand', async ({
  page,
}) => {
  await open(page);
  await page.evaluate(() => {
    Object.defineProperty(navigator, 'clipboard', {
      configurable: true,
      value: {
        writeText: () => Promise.reject(new Error('blocked')),
      },
    });
    window.historyTest.setAiApps({ on: true });
  });
  await settings(page);
  await copy(page).click();
  await expect(section(page).getByRole('status').last()).toHaveText(
    'Copying is blocked here. The entry is selected, so you can copy it yourself.',
  );
  await expect(entry(page)).toBeFocused();
  expect(
    await entry(page).evaluate((field: HTMLTextAreaElement) =>
      field.value.slice(field.selectionStart, field.selectionEnd),
    ),
  ).toBe(await entry(page).inputValue());
});

test('sharing one of two meetings marks that one only, and stopping unmarks it', async ({
  page,
}) => {
  await open(page);
  await page.evaluate(() => window.historyTest.setAiApps({ on: true }));
  await openMeeting(page, 'Supplier call');
  await expect(tick(page)).not.toBeChecked();
  await expect(tick(page)).toHaveAccessibleDescription(
    'Ticking this shares it with every AI app connected to TalkQTE on this computer.',
  );
  await tick(page).check();
  await expect(tick(page)).toBeChecked();
  await expect(tick(page)).toHaveAccessibleDescription(
    'Every AI app connected to TalkQTE on this computer can read it. What was read cannot be taken back.',
  );
  // In its own view, beside its date and length.
  await expect(mark(page)).toBeVisible();
  const axe = await new AxeBuilder({ page }).include('.history').analyze();
  expect(axe.violations).toEqual([]);

  // In the list: on that meeting and not on the other.
  await page.getByRole('button', { name: 'Back to meetings' }).click();
  await expect(row(page, 'Supplier call')).toContainText(MARK);
  await expect(row(page, 'Garden rota')).not.toContainText(MARK);
  await expect(row(page, 'Supplier call')).toHaveAccessibleName(
    new RegExp(`${MARK}$`, 'i'),
  );
  // The list has no control for it: sharing is chosen inside the meeting.
  await expect(tick(page)).toHaveCount(0);
  expect(
    (await page.evaluate(() => window.historyTest.meetings())).map(
      (meeting) => [meeting.title, !!meeting.sharedWithAiApps],
    ),
  ).toEqual(
    expect.arrayContaining([
      ['Supplier call', true],
      ['Garden rota', false],
    ]),
  );

  await settings(page);
  await expect(section(page).getByRole('status').first()).toHaveText(
    '1 meeting is shared. Each says so in Meetings; open one to stop sharing it.',
  );

  // Turning the feature off takes the marks and the tick box away, and
  // Settings still says what turning it on again would share.
  await theSwitch(page).uncheck();
  await expect(theSwitch(page)).not.toBeChecked();
  await expect(section(page).getByRole('status').first()).toHaveText(
    '1 meeting is already marked to share from before. Turning this on shares it again.',
  );
  await expect(entry(page)).toHaveCount(0);
  await meetings(page);
  await expect(mark(page)).toHaveCount(0);
  await row(page, 'Supplier call').click();
  await expect(tick(page)).toHaveCount(0);

  // On again: the earlier choice counts again, and can be stopped.
  await settings(page);
  await page.waitForTimeout(600);
  await theSwitch(page).check();
  await expect(section(page).getByRole('status').first()).toContainText(
    '1 meeting is shared.',
  );
  await openMeeting(page, 'Supplier call');
  await expect(tick(page)).toBeChecked();
  await page.waitForTimeout(600);
  await tick(page).uncheck();
  await expect(tick(page)).not.toBeChecked();
  await expect(mark(page)).toHaveCount(0);
  await settings(page);
  await expect(section(page).getByRole('status').first()).toContainText(
    'No meetings are shared yet.',
  );
});

test('a choice that could not be saved is said, and the switch shows what is saved', async ({
  page,
}) => {
  await open(page);
  await settings(page);
  const refusal =
    'That could not be saved, so nothing changed: AI apps can read what they could before.';
  await page.evaluate(
    (message) => window.historyTest.failNext(message),
    refusal,
  );
  await theSwitch(page).click();
  await expect(section(page).getByRole('alert')).toHaveText(refusal);
  await expect(theSwitch(page)).not.toBeChecked();
  await expect(entry(page)).toHaveCount(0);
  // The next try works, and the refusal goes.
  await page.waitForTimeout(600);
  await theSwitch(page).click();
  await expect(theSwitch(page)).toBeChecked();
  await expect(section(page).getByRole('alert')).toHaveCount(0);

  // Turning it off fails: it stays on, and says that AI apps still read.
  await page.waitForTimeout(600);
  await page.evaluate(
    (message) => window.historyTest.failNext(message),
    refusal,
  );
  await theSwitch(page).click();
  await expect(section(page).getByRole('alert')).toHaveText(refusal);
  await expect(theSwitch(page)).toBeChecked();
  await expect(entry(page)).toBeVisible();
  // The refusal is directly under the switch that was pressed: above what
  // the switch means, the count and where to choose.
  const top = async (part: ReturnType<typeof section>) =>
    (await part.boundingBox())!.y;
  const refused = await top(section(page).getByRole('alert'));
  expect(refused).toBeGreaterThan(await top(theSwitch(page)));
  for (const below of [
    section(page).getByText('AI apps can read the saved meetings you share'),
    section(page).getByRole('status').first(),
    section(page).getByRole('button', { name: 'Choose in Meetings' }),
  ])
    expect(refused).toBeLessThan(await top(below));
});

for (const [fixed, reason] of [
  [
    'labRun',
    'This can’t be changed in a lab run: lab runs don’t share meetings with AI apps.',
  ],
  [
    'newerSettings',
    'This can’t be changed here: your settings were saved by a newer version of TalkQTE, which this version leaves as they are. AI apps read nothing through this version.',
  ],
  [
    'noFolder',
    'This can’t be changed in this launch: TalkQTE has no folder to save settings in.',
  ],
] as const)
  test(`the switch is there but cannot be changed, with the reason (${fixed})`, async ({
    page,
  }) => {
    await open(page);
    await page.evaluate(
      (value) => window.historyTest.setAiApps({ fixed: value }),
      fixed,
    );
    await settings(page);
    await expect(theSwitch(page)).toBeDisabled();
    await expect(theSwitch(page)).not.toBeChecked();
    await expect(section(page)).toContainText(reason);
    await expect(theSwitch(page)).toHaveAccessibleDescription(
      new RegExp(reason.slice(0, 40)),
    );
    await expect(entry(page)).toHaveCount(0);
    await openMeeting(page, 'Supplier call');
    await expect(tick(page)).toHaveCount(0);
  });

test('a status that could not be read says why the switch cannot be changed', async ({
  page,
}) => {
  await open(page);
  // It is on in the fictional settings file, and the page is not told.
  await page.evaluate(() =>
    window.historyTest.setAiApps({ on: true, unreadable: true }),
  );
  await settings(page);
  await expect(theSwitch(page)).toBeDisabled();
  const reason =
    'This can’t be changed just now: TalkQTE could not read this setting, so it may be on or off.';
  await expect(section(page)).toContainText(reason);
  // It does not say Off: the program an AI app starts reads the settings
  // file by itself, so one that was on is still on.
  const means =
    'When on, AI apps can read the saved meetings you share, one by one, and no others. If it was on before, they still can.';
  await expect(section(page)).toContainText(means);
  await expect(section(page)).not.toContainText('Off.');
  await expect(section(page).getByRole('status').first()).toHaveText('');
  for (const words of [reason, means]) expect(sheet()).toContain(words);
  await expect(theSwitch(page)).toHaveAccessibleDescription(
    new RegExp(reason.slice(0, 40)),
  );
  await expect(entry(page)).toHaveCount(0);
  expect(await calls(page, 'set_meetings_for_ai_apps')).toEqual([]);
  // Read again once it answers: the switch shows what the file holds.
  await page.evaluate(() =>
    window.historyTest.setAiApps({ unreadable: false }),
  );
  await meetings(page);
  await settings(page);
  await expect(theSwitch(page)).toBeEnabled();
  await expect(theSwitch(page)).toBeChecked();
  await expect(section(page)).not.toContainText(reason);
});

test('a meeting’s tick that could not be saved is said and shows what is saved', async ({
  page,
}) => {
  await open(page);
  await page.evaluate(() => window.historyTest.setAiApps({ on: true }));
  await openMeeting(page, 'Supplier call');
  // Rust's sentence for a meeting it could not write.
  const refusal = 'The meeting could not be saved. Nothing was changed.';
  await page.evaluate(
    (message) => window.historyTest.failNext(message),
    refusal,
  );
  await tick(page).click();
  await expect(page.getByRole('alert')).toHaveText(refusal);
  await expect(tick(page)).not.toBeChecked();
  await expect(mark(page)).toHaveCount(0);
  expect(
    (await page.evaluate(() => window.historyTest.meetings())).some(
      (meeting) => meeting.sharedWithAiApps,
    ),
  ).toBe(false);
});

test('every refusal the specimen sheet shows is a sentence the app sends', () => {
  const file = (path: string) => readFileSync(path, 'utf8');
  const sent =
    file('src-tauri/src/meeting_history.rs') +
    file('src-tauri/src/meetings_for_ai_apps_commands.rs');
  const shown = [
    ...file('docs/brand/meetings-for-ai-apps.html').matchAll(
      /<(?:p|div) role="alert">([^<]+)<\/(?:p|div)>/g,
    ),
  ].map(([, words]) => words.trim().replace(/\s+/g, ' '));
  // The switch that was not saved, and the tick that was not.
  expect(shown).toHaveLength(2);
  for (const words of shown) expect(sent).toContain(`"${words}"`);
});

test('a meeting deleted while its tick is being pressed is closed, with the reason', async ({
  page,
}) => {
  await open(page);
  await page.evaluate(() => window.historyTest.setAiApps({ on: true }));
  await openMeeting(page, 'Supplier call');
  await page.evaluate(() =>
    window.historyTest.holdNextWrite('set_kept_meeting_shared_with_ai_apps'),
  );
  await tick(page).click();
  await expect
    .poll(() => page.evaluate(() => window.historyTest.writeHeld()))
    .toBe(true);
  // Deleted elsewhere, and this page is not told.
  await page.evaluate(() => {
    const gone = window.historyTest
      .meetings()
      .find((meeting) => meeting.title === 'Supplier call')!;
    return window.historyTest.deleteExternal(gone.id, true);
  });
  await page.evaluate(() => window.historyTest.releaseWrite());
  await expect(page.getByRole('alert')).toHaveText(
    'That meeting is no longer saved.',
  );
  await expect(row(page, 'Garden rota')).toBeVisible();
  await expect(row(page, 'Supplier call')).toHaveCount(0);
  await expect(mark(page)).toHaveCount(0);
  // The list can be used again.
  await row(page, 'Garden rota').click();
  await expect(tick(page)).toBeEnabled();
  await expect(tick(page)).not.toBeChecked();
});

test('a doubled or held press switches once, in Settings and on a meeting', async ({
  page,
}) => {
  await open(page);
  await settings(page);

  // A double tap.
  await theSwitch(page).dblclick();
  await expect(theSwitch(page)).toBeChecked();
  expect(await calls(page, 'set_meetings_for_ai_apps')).toEqual([{ on: true }]);
  await page.waitForTimeout(600);

  // Space pressed twice in a row, then held.
  await theSwitch(page).focus();
  await page.keyboard.press('Space');
  await page.keyboard.press('Space');
  await expect(theSwitch(page)).not.toBeChecked();
  await page.waitForTimeout(600);
  await page.keyboard.down('Space');
  for (let repeat = 0; repeat < 5; repeat++) await page.keyboard.down('Space');
  await page.keyboard.up('Space');
  await expect(theSwitch(page)).toBeChecked();
  // Enter does not press a tick box, once or held.
  await page.keyboard.down('Enter');
  await page.keyboard.down('Enter');
  await page.keyboard.up('Enter');
  await page.waitForTimeout(100);
  await expect(theSwitch(page)).toBeChecked();
  expect(await calls(page, 'set_meetings_for_ai_apps')).toEqual([
    { on: true },
    { on: false },
    { on: true },
  ]);
  await expect(theSwitch(page)).toBeFocused();

  await openMeeting(page, 'Supplier call');
  await tick(page).dblclick();
  await expect(tick(page)).toBeChecked();
  await page.waitForTimeout(600);
  await tick(page).focus();
  await page.keyboard.press('Space');
  await page.keyboard.press('Space');
  await expect(tick(page)).not.toBeChecked();
  await page.waitForTimeout(100);
  expect(
    (await calls(page, 'set_kept_meeting_shared_with_ai_apps')).map(
      (args) => (args as { shared: boolean }).shared,
    ),
  ).toEqual([true, false]);
});

test('while a change is being saved the switch shows what is saved, and a second press waits', async ({
  page,
}) => {
  await open(page);
  await settings(page);
  await page.evaluate(() =>
    window.historyTest.holdNextWrite('set_meetings_for_ai_apps'),
  );
  await theSwitch(page).click();
  await expect
    .poll(() => page.evaluate(() => window.historyTest.writeHeld()))
    .toBe(true);
  // Not saved yet: not shown as on, and no entry to give to an AI app.
  await expect(theSwitch(page)).not.toBeChecked();
  await expect(theSwitch(page)).toHaveAttribute('aria-busy', 'true');
  await expect(entry(page)).toHaveCount(0);
  // A press meanwhile is the same press.
  await theSwitch(page).click();
  await page.evaluate(() => window.historyTest.releaseWrite());
  await expect(theSwitch(page)).toBeChecked();
  await expect(entry(page)).toBeVisible();
  expect(await calls(page, 'set_meetings_for_ai_apps')).toEqual([{ on: true }]);

  // The same on a meeting.
  await openMeeting(page, 'Supplier call');
  await page.evaluate(() =>
    window.historyTest.holdNextWrite('set_kept_meeting_shared_with_ai_apps'),
  );
  await tick(page).click();
  await expect
    .poll(() => page.evaluate(() => window.historyTest.writeHeld()))
    .toBe(true);
  await expect(tick(page)).not.toBeChecked();
  await expect(mark(page)).toHaveCount(0);
  await tick(page).click();
  await page.evaluate(() => window.historyTest.releaseWrite());
  await expect(tick(page)).toBeChecked();
  expect(
    await calls(page, 'set_kept_meeting_shared_with_ai_apps'),
  ).toHaveLength(1);
});

test('every control is reached and pressed by keyboard, and keeps the focus', async ({
  page,
  browserName,
}) => {
  // Safari's Tab stops at fields only; with Option it stops at every control.
  const tab =
    browserName === 'webkit' && process.platform === 'darwin'
      ? 'Alt+Tab'
      : 'Tab';
  await open(page);
  await page.evaluate(() => {
    Object.defineProperty(navigator, 'clipboard', {
      configurable: true,
      value: { writeText: async () => {} },
    });
  });
  await settings(page);
  await theSwitch(page).focus();
  await page.keyboard.press('Space');
  await expect(theSwitch(page)).toBeChecked();
  await expect(theSwitch(page)).toBeFocused();

  // Tab goes on to where to choose, the entry and Copy, in that order.
  await page.keyboard.press(tab);
  await expect(
    section(page).getByRole('button', { name: 'Choose in Meetings' }),
  ).toBeFocused();
  await page.keyboard.press(tab);
  await expect(entry(page)).toBeFocused();
  await page.keyboard.press(tab);
  await expect(copy(page)).toBeFocused();
  await page.keyboard.press('Enter');
  await expect(section(page).getByRole('status').last()).toHaveText('Copied.');
  await expect(copy(page)).toBeFocused();

  await openMeeting(page, 'Supplier call');
  await tick(page).focus();
  await page.keyboard.press('Space');
  await expect(tick(page)).toBeChecked();
  await expect(tick(page)).toBeFocused();
});

test('Choose in Meetings leaves the keyboard on the Meetings page', async ({
  page,
}) => {
  await open(page);
  await page.evaluate(() => window.historyTest.setAiApps({ on: true }));
  await settings(page);
  await section(page)
    .getByRole('button', { name: 'Choose in Meetings' })
    .focus();
  await page.keyboard.press('Enter');
  await expect(row(page, 'Supplier call')).toBeVisible();
  // The button pressed is gone with Settings: the focus is on the page that
  // opened, not on nothing.
  await expect(
    page.getByRole('heading', { name: 'Meetings', exact: true, level: 1 }),
  ).toBeFocused();
});

test.describe('on a phone-sized touch screen', () => {
  test.use({ hasTouch: true, viewport: { width: 390, height: 844 } });

  test('every control is a 44px target and is pressed by a tap', async ({
    page,
  }) => {
    await open(page);
    expect(
      await page.evaluate(() => matchMedia('(pointer: coarse)').matches),
      'the screen this test means',
    ).toBe(true);
    /** Width and height of what is pressed: a tick box is pressed by its
     * label. */
    const target = (control: ReturnType<typeof tick>) =>
      control.evaluate((element) => {
        const pressed = element.closest('label') ?? element;
        const { width, height } = pressed.getBoundingClientRect();
        return Math.min(width, height);
      });
    await settings(page);
    expect(await target(theSwitch(page))).toBeGreaterThanOrEqual(44);
    await page.getByText(SWITCH).tap();
    await expect(theSwitch(page)).toBeChecked();
    for (const control of [
      copy(page),
      entry(page),
      section(page).getByRole('button', { name: 'Choose in Meetings' }),
    ])
      expect(await target(control)).toBeGreaterThanOrEqual(44);
    // Nothing is cut off or pushed off the side.
    expect(
      await page.evaluate(
        () => document.documentElement.scrollWidth <= innerWidth,
      ),
    ).toBe(true);
    await copy(page).tap();
    await expect(section(page).getByRole('status').last()).not.toHaveText('');

    await section(page)
      .getByRole('button', { name: 'Choose in Meetings' })
      .tap();
    await row(page, 'Supplier call').tap();
    await expect(tick(page)).toBeVisible();
    expect(await target(tick(page))).toBeGreaterThanOrEqual(44);
    await page.getByText(TICK, { exact: true }).tap();
    await expect(tick(page)).toBeChecked();
    await expect(mark(page)).toBeVisible();
  });
});
