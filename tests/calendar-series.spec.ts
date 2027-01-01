// A series suggested by the calendar: the offer row after Stop and on a saved
// meeting, and its switch in Settings. Fictional meetings only: no Google
// account, calendar, event, microphone, provider or network request. Which
// meetings came from one repeating event, the counting and every removal are
// native and covered by the Rust tests; these tests check what the page shows
// and sends for the native replies.
import AxeBuilder from '@axe-core/playwright';
import { expect, test, type Page } from '@playwright/test';
import type { KeptMeeting } from '../src/lib/meetingHistory';
import { heldArrowIsLeftAlone } from './fixtures/held-keys';
import { startLive } from './fixtures/stand-in';
import type {} from './fixtures/native-calendar-series';
import type {} from './fixtures/native-meeting-history';
import type {} from './fixtures/native-microphone';

const SERIES = 'Thursday planning';
// Before any day these tests run on, so the call a test saves is the newest.
const EARLIER = new Date(2026, 0, 8, 10, 0).getTime();

const saved = (
  title: string,
  startedAtMs: number,
): Omit<KeptMeeting, 'id' | 'revision'> => ({
  title,
  startedAtMs,
  durationMs: 1_500_000,
  sources: 'microphone',
  notes: '',
  meetingNotes: ['## Open questions', '- Who books the venue?'].join('\n'),
  notesRevision: 1,
  cues: [],
  transcript: [{ atMs: 9_000, text: 'Fictional: the venue is still open.' }],
});

// Two earlier meetings of the repeating event, and a one-off with a title
// that only looks alike.
const MEETINGS = [
  saved(SERIES, EARLIER),
  saved(SERIES, EARLIER - 7 * 86_400_000),
  saved('Supplier review', EARLIER - 86_400_000),
];

/** Longer than the time in which a second press is taken for the first. */
const SETTLED_MS = 650;

/** With a Google account and, unless the test is about it, the setting on. */
async function open(page: Page, query = '&dcMode=connected&series=on') {
  await page.emulateMedia({ reducedMotion: 'reduce' });
  await page.addInitScript((meetings) => {
    (window as typeof window & { standInMeetings?: unknown }).standInMeetings =
      meetings;
  }, MEETINGS);
  await page.route(/:\d+\/(\?.*)?$/, async (route) => {
    if (route.request().resourceType() !== 'document') return route.continue();
    const response = await route.fetch();
    await route.fulfill({
      response,
      body: (await response.text()).replace(
        '/src/main.tsx',
        '/tests/fixtures/native-calendar-series.ts',
      ),
    });
  });
  await page.goto(`/?live&keys=set${query}`);
  await page.waitForFunction(() => !!window.calendarSeriesTest);
}

const row = (page: Page) => page.locator('.calendar-series-offer');
const result = (page: Page) => row(page).getByRole('status');
const sent = (page: Page, cmd: string) =>
  page.evaluate(
    (name) =>
      window.calendarSeriesTest.calls().filter((call) => call.cmd === name),
    cmd,
  );

/** The saved meetings of the fictional repeating event, newest first. */
const occurrenceIds = (page: Page, count: number) =>
  page.evaluate(
    ([title, n]) =>
      window.historyTest
        .meetings()
        .filter((meeting) => meeting.title === title)
        .sort((a, b) => b.startedAtMs - a.startedAtMs)
        .slice(0, n as number)
        .map((meeting) => meeting.id),
    [SERIES, count] as const,
  );

/** The native side holds `count` earlier meetings for the event. */
async function earlier(page: Page, count: number) {
  const ids = await occurrenceIds(page, count);
  await page.evaluate(
    ([name, held]) =>
      window.calendarSeriesTest.occurrences(name as string, held as string[]),
    [SERIES, ids] as const,
  );
  return ids;
}

/** A call, from an occurrence of the repeating event or not, then Stop. */
async function callAndStop(page: Page, occurrence = true) {
  if (occurrence)
    await page.evaluate(() =>
      window.calendarSeriesTest.nextSaveIsAnOccurrence(),
    );
  await startLive(page);
  await speakAndStop(page);
}

/** One fictional line, then the person's own Stop. */
async function speakAndStop(page: Page) {
  await page.evaluate(() =>
    window.liveTest.publish({
      transcript: [
        {
          id: 's-0',
          atMs: 61_000,
          speaker: 'Speaker 1',
          speakerId: 0,
          text: 'Fictional: the venue is booked for the 21st.',
        },
      ],
      elapsedMs: 120_000,
    }),
  );
  await page
    .getByRole('button', { name: 'Stop live session', exact: true })
    .click();
  await page.getByRole('button', { name: /^End (and save|meeting)$/ }).click();
  await expect(
    page.getByRole('heading', { name: 'Live session ended' }),
  ).toBeVisible();
  await expect(
    page.getByRole('button', { name: 'Open in Meetings' }),
  ).toBeVisible();
}

/** The meeting the call just saved; the stand-in titles it by its time. */
const savedCall = (page: Page) =>
  page.evaluate(
    () =>
      window.historyTest
        .meetings()
        .find((meeting) => meeting.title.startsWith('Meeting,'))!.id,
  );

async function openSaved(page: Page, title: RegExp) {
  await page.getByRole('button', { name: 'Meetings', exact: true }).click();
  const back = page.getByRole('button', { name: 'Back to meetings' });
  if (await back.isVisible()) await back.click();
  await page.getByRole('button', { name: title }).first().click();
  await expect(page.getByRole('heading', { level: 1 })).toBeVisible();
}

async function shot(page: Page, name: string, width: number) {
  if (!process.env.CALENDAR_SERIES_SHOTS) return;
  await row(page).scrollIntoViewIfNeeded();
  await page.screenshot({
    path: `${process.env.CALENDAR_SERIES_SHOTS}/${name}-${width}-${test.info().project.name}.png`,
    fullPage: true,
  });
}

async function fits(page: Page, width: number) {
  expect(
    await page.evaluate(
      () => document.documentElement.scrollWidth - innerWidth,
    ),
  ).toBeLessThanOrEqual(0);
  if (width > 520) return;
  for (const button of await row(page).getByRole('button').all())
    expect((await button.boundingBox())!.height).toBeGreaterThanOrEqual(44);
}

/** WebKit on macOS reaches buttons with Option+Tab only. */
const tabKey = (browserName: string) =>
  browserName === 'webkit' && process.platform === 'darwin' ? 'Alt+Tab' : 'Tab';

for (const width of [390, 1320]) {
  test(`after Stop the second occurrence is offered once, and one press links it, at ${width}`, async ({
    page,
    browserName,
  }) => {
    await page.setViewportSize({ width, height: 880 });
    await open(page);
    const [first] = await earlier(page, 1);
    await callAndStop(page);

    const day = await page.evaluate(
      (ms) =>
        new Date(ms).toLocaleDateString(undefined, {
          day: 'numeric',
          month: 'short',
          year: 'numeric',
        }),
      EARLIER,
    );
    await expect(row(page)).toBeVisible();
    await expect(
      page.getByRole('group', { name: `Part of ${SERIES}?` }),
    ).toHaveText(
      `Part of ${SERIES}?This meeting and the one on ${day} came from the same repeating calendar event. Link them to see what was left open last time. Later meetings from this event join when they are saved.Link meetingsNot a series`,
    );
    // It takes no focus when it appears, and says nothing until answered.
    expect(
      await row(page).evaluate((node) => node.contains(document.activeElement)),
    ).toBe(false);
    await expect(result(page)).toBeEmpty();
    await fits(page, width);
    expect(
      (
        await new AxeBuilder({ page })
          .include('.calendar-series-offer')
          .analyze()
      ).violations,
    ).toEqual([]);
    await shot(page, 'offer-new', width);

    // Reading order: Link meetings, then Not a series.
    const link = row(page).getByRole('button', { name: 'Link meetings' });
    await link.focus();
    await expect(link).toBeFocused();
    await page.keyboard.press(tabKey(browserName));
    await expect(
      row(page).getByRole('button', { name: 'Not a series' }),
    ).toBeFocused();

    // Two presses in the same place: one command, and the button that
    // arrives under the pointer is not pressed.
    await link.dblclick();
    const since = row(page).getByRole('button', {
      name: `Since last time: ${SERIES}`,
    });
    await expect(since).toBeFocused();
    await expect(result(page)).toHaveText(`Linked as ${SERIES}.`);
    await expect(row(page).getByRole('button')).toHaveCount(1);
    const accepted = await sent(page, 'accept_calendar_series');
    expect(accepted).toHaveLength(1);
    const newest = await savedCall(page);
    expect(accepted[0].args).toEqual({
      meetingId: newest,
      members: expect.arrayContaining([
        { id: newest, revision: expect.any(Number) },
        { id: first, revision: expect.any(Number) },
      ]),
      seriesId: null,
    });
    expect((accepted[0].args.members as unknown[]).length).toBe(2);
    await expect(
      page.getByRole('heading', { name: 'Live session ended' }),
    ).toBeVisible();
    await fits(page, width);
    await shot(page, 'accepted', width);

    // Once the press has settled, the button opens Since last time.
    await page.waitForTimeout(SETTLED_MS);
    await since.click();
    await expect(
      page.getByRole('heading', { name: new RegExp(SERIES) }).first(),
    ).toBeVisible();
    await expect(page.getByText('Who books the venue?').first()).toBeVisible();
  });

  test(`Not a series is one command, moves focus to its sentence and is not asked again, at ${width}`, async ({
    page,
  }) => {
    await page.setViewportSize({ width, height: 880 });
    await open(page);
    await earlier(page, 1);
    await callAndStop(page);

    await row(page).getByRole('button', { name: 'Not a series' }).dblclick();
    await expect(result(page)).toHaveText(
      'Not linked. TalkQTE won’t ask again for this calendar event. You can still use Link meetings.',
    );
    await expect(result(page)).toBeFocused();
    await expect(row(page).getByRole('button')).toHaveCount(0);
    expect(await sent(page, 'decline_calendar_series')).toHaveLength(1);
    expect(await sent(page, 'accept_calendar_series')).toHaveLength(0);
    await fits(page, width);
    await shot(page, 'declined', width);

    // Nothing was linked, and the saved meeting does not ask.
    await page.waitForTimeout(SETTLED_MS);
    await page.getByRole('button', { name: 'Open in Meetings' }).click();
    await expect(
      page.getByRole('button', { name: 'Link meetings', exact: true }),
    ).toBeVisible();
    await expect(row(page)).toHaveCount(0);
    await expect(
      page.getByRole('button', { name: /^Since last time/ }),
    ).toHaveCount(0);
  });

  test(`a saved meeting offers to add the others to the series that holds some of them, at ${width}`, async ({
    page,
  }) => {
    await page.setViewportSize({ width, height: 880 });
    await open(page);
    const [newer, older] = await occurrenceIds(page, 2);
    // The person linked the older one with another meeting by hand.
    const other = await page.evaluate(
      () =>
        window.historyTest
          .meetings()
          .find((meeting) => meeting.title === 'Supplier review')!.id,
    );
    await page.evaluate(
      ([a, b]) =>
        (
          window as unknown as {
            __TAURI_INTERNALS__: {
              invoke: (cmd: string, args: unknown) => Promise<unknown>;
            };
          }
        ).__TAURI_INTERNALS__.invoke('create_meeting_series', {
          name: 'Planning sync',
          members: [
            { id: a, revision: 1 },
            { id: b, revision: 1 },
          ],
        }),
      [older, other],
    );
    await earlier(page, 2);

    await openSaved(page, new RegExp(`^${SERIES}`));
    await expect(
      page.getByRole('group', { name: 'Part of Planning sync?' }),
    ).toHaveText(
      'Part of Planning sync?This meeting came from the same repeating calendar event as 1 meeting in your series Planning sync. Add it, and later ones when they are saved.Add to seriesNot a series',
    );
    await fits(page, width);
    await shot(page, 'offer-add', width);

    await row(page).getByRole('button', { name: 'Add to series' }).click();
    await expect(result(page)).toHaveText('Linked as Planning sync.');
    // The header already has the way in, so the row adds no second button.
    await expect(row(page).getByRole('button')).toHaveCount(0);
    await expect(
      page.getByRole('button', { name: 'Since last time: Planning sync' }),
    ).toHaveCount(1);
    const accepted = await sent(page, 'accept_calendar_series');
    expect(accepted).toHaveLength(1);
    expect(accepted[0].args.meetingId).toBe(newer);
    expect(accepted[0].args.seriesId).toEqual(expect.any(String));
    await shot(page, 'accepted-in-meetings', width);
  });

  test(`after an earlier yes the next occurrence joins and can be removed, at ${width}`, async ({
    page,
  }) => {
    await page.setViewportSize({ width, height: 880 });
    await open(page);
    const ids = await occurrenceIds(page, 2);
    await page.evaluate(
      async ([name, members]) => {
        const series = await (
          window as unknown as {
            __TAURI_INTERNALS__: {
              invoke: (cmd: string, args: unknown) => Promise<unknown>;
            };
          }
        ).__TAURI_INTERNALS__.invoke('create_meeting_series', {
          name,
          members: (members as string[]).map((id) => ({ id, revision: 1 })),
        });
        window.calendarSeriesTest.linkedAs(
          series as Parameters<typeof window.calendarSeriesTest.linkedAs>[0],
        );
      },
      [SERIES, ids] as const,
    );
    await callAndStop(page);

    await expect(result(page)).toHaveText(`Added to ${SERIES}.`);
    await expect(row(page).getByRole('button')).toHaveText([
      `Since last time: ${SERIES}`,
      'Remove from series',
    ]);
    expect(
      await row(page).evaluate((node) => node.contains(document.activeElement)),
    ).toBe(false);
    await fits(page, width);
    await shot(page, 'joined', width);

    await row(page)
      .getByRole('button', { name: 'Remove from series' })
      .dblclick();
    await expect(result(page)).toHaveText(`Removed from ${SERIES}.`);
    await expect(result(page)).toBeFocused();
    await expect(row(page).getByRole('button')).toHaveCount(0);
    const unlinks = await page.evaluate(
      () =>
        window.historyTest.calls.filter(
          (call) => call.command === 'unlink_meeting_from_series',
        ).length,
    );
    expect(unlinks).toBe(1);
    await shot(page, 'removed', width);
  });

  test(`a press on meetings that changed is refused in words, at ${width}`, async ({
    page,
  }) => {
    await page.setViewportSize({ width, height: 880 });
    await open(page);
    await earlier(page, 1);
    await callAndStop(page);
    await page.evaluate(() => window.calendarSeriesTest.refuseNext());

    await row(page).getByRole('button', { name: 'Link meetings' }).click();
    await expect(result(page)).toHaveText(
      'These meetings changed since this was shown. Open the meeting again.',
    );
    await expect(result(page)).toBeFocused();
    await expect(row(page).getByRole('button')).toHaveCount(0);
    await fits(page, width);
    await shot(page, 'refused', width);
  });
}

test('a held arrow key still scrolls from the answers to the offer', async ({
  page,
}) => {
  await open(page);
  await earlier(page, 1);
  await callAndStop(page);
  await heldArrowIsLeftAlone(page, [
    row(page).getByRole('button', { name: 'Link meetings' }),
    row(page).getByRole('button', { name: 'Not a series' }),
  ]);
});

test('no row for a first occurrence, a session that was not from the event, a look-alike title, or during a call', async ({
  page,
}) => {
  await open(page);
  // First occurrence: the native side holds only the meeting just saved.
  await callAndStop(page);
  await expect
    .poll(async () => (await sent(page, 'calendar_series_state')).length)
    .toBeGreaterThan(0);
  await expect(row(page)).toHaveCount(0);

  // An ad hoc session beside two meetings of the event: it has no part.
  await earlier(page, 2);
  await openSaved(page, /^Supplier review/);
  await expect
    .poll(async () =>
      (await sent(page, 'calendar_series_state')).some(
        (call) => call.args.afterStop === false,
      ),
    )
    .toBe(true);
  await expect(row(page)).toHaveCount(0);

  // The meetings of the event do ask.
  await openSaved(page, new RegExp(`^${SERIES}`));
  await expect(row(page)).toBeVisible();
});

test('nothing is offered or asked in Meetings while a session is live', async ({
  page,
}) => {
  await open(page);
  await earlier(page, 2);
  await startLive(page);
  await expect
    .poll(() => page.evaluate(() => window.liveTest.session().status))
    .toBe('running');
  await openSaved(page, new RegExp(`^${SERIES}`));
  await expect(
    page.getByRole('button', { name: 'Link meetings', exact: true }),
  ).toBeVisible();
  await expect(row(page)).toHaveCount(0);
  // The page does not even ask during a call.
  expect(await sent(page, 'calendar_series_state')).toHaveLength(0);
});

test('a row already open when a session starts goes, and neither answer is taken during the call', async ({
  page,
}) => {
  await open(page);
  const [newest] = await earlier(page, 2);
  // The other order: the saved occurrence is open first, with its row.
  await openSaved(page, new RegExp(`^${SERIES}`));
  await expect(
    row(page).getByRole('button', { name: 'Not a series' }),
  ).toBeVisible();

  await startLive(page);
  await expect
    .poll(() => page.evaluate(() => window.liveTest.session().status))
    .toBe('running');
  await expect(row(page)).toHaveCount(0);
  // Meetings itself is still there; only the row went.
  await expect(
    page.getByRole('button', { name: 'Link meetings', exact: true }),
  ).toBeVisible();
  const asked = (await sent(page, 'calendar_series_state')).length;

  // The native side refuses both answers during a call, as the stand-in
  // does here; nothing is recorded.
  const refused = await page.evaluate(async (meetingId) => {
    const { invoke } = (
      window as unknown as {
        __TAURI_INTERNALS__: {
          invoke: (cmd: string, args: unknown) => Promise<unknown>;
        };
      }
    ).__TAURI_INTERNALS__;
    const outcome = async (cmd: string, args: unknown) =>
      invoke(cmd, args).then(
        () => 'taken',
        (problem) => String(problem),
      );
    return [
      await outcome('decline_calendar_series', { meetingId }),
      await outcome('accept_calendar_series', {
        meetingId,
        members: [],
        seriesId: null,
      }),
    ];
  }, newest);
  expect(refused).toEqual([
    'These meetings changed since this was shown. Open the meeting again.',
    'These meetings changed since this was shown. Open the meeting again.',
  ]);
  expect(await page.evaluate(() => window.calendarSeriesTest.state())).toEqual(
    expect.objectContaining({ declined: false, linked: false }),
  );
  // Nothing more was read for the row while the call ran.
  expect(await sent(page, 'calendar_series_state')).toHaveLength(asked);

  // After the call the row is back and takes an answer.
  await page.getByRole('button', { name: 'Notebook', exact: true }).click();
  await speakAndStop(page);
  await openSaved(page, new RegExp(`^${SERIES}`));
  await row(page).getByRole('button', { name: 'Not a series' }).click();
  await expect(result(page)).toContainText('Not linked.');
  expect(await sent(page, 'decline_calendar_series')).toHaveLength(2);
});

test('the ended session asks for the second and third occurrence only; Meetings still asks', async ({
  page,
}) => {
  await open(page);
  // Two earlier meetings of the event: this call is the third.
  await earlier(page, 2);
  await callAndStop(page);
  await expect(
    page.getByRole('group', { name: `Part of ${SERIES}?` }),
  ).toContainText('This meeting and 2 others came from');

  // A fourth: nothing after Stop, and the row waits on the saved meeting.
  await page
    .getByRole('button', { name: 'Start live session', exact: true })
    .first()
    .waitFor();
  await callAndStop(page);
  await expect
    .poll(
      async () =>
        new Set(
          (await sent(page, 'calendar_series_state'))
            .filter((call) => call.args.afterStop === true)
            .map((call) => call.args.meetingId),
        ).size,
    )
    .toBe(2);
  await expect(row(page)).toHaveCount(0);
  await page.getByRole('button', { name: 'Open in Meetings' }).click();
  await expect(
    page.getByRole('group', { name: `Part of ${SERIES}?` }),
  ).toContainText('This meeting and 3 others came from');
});

async function openSettingsSection(page: Page, name: string) {
  await page
    .getByRole('navigation', { name: 'Settings sections' })
    .getByRole('link', { name, exact: true })
    .click();
}

async function openCalendarSettings(page: Page) {
  await page.getByRole('button', { name: 'Settings', exact: true }).click();
  await openSettingsSection(page, 'Capture & prompts');
}

test('until the setting is turned on, no saved meeting is counted and nothing asks', async ({
  page,
}) => {
  await open(page, '&dcMode=connected');
  await callAndStop(page);
  await expect
    .poll(async () => (await sent(page, 'calendar_series_state')).length)
    .toBeGreaterThan(0);
  await expect(row(page)).toHaveCount(0);
  expect(await page.evaluate(() => window.calendarSeriesTest.state())).toEqual({
    meetingIds: [],
    declined: false,
    linked: false,
  });
  // The only place that names it is its own switch in Settings.
  await expect(
    page.getByText(/repeating/i).locator('visible=true'),
  ).toHaveCount(0);
  expect(await sent(page, 'set_suggest_calendar_series')).toHaveLength(0);
});

for (const width of [390, 1320]) {
  test(`setting: off until turned on, says what that agrees to, saved, and off or Reset settings removes what was held, at ${width}`, async ({
    page,
  }) => {
    await page.setViewportSize({ width, height: 880 });
    await open(page, '&dcMode=connected');
    await openCalendarSettings(page);
    const section = page.getByRole('region', { name: 'Connected calendars' });
    const setting = section.getByRole('checkbox', {
      name: 'Suggest a series for repeating meetings',
    });
    await expect(setting).not.toBeChecked();
    // Before the press: what is read, what is kept and where, how to undo it.
    const words =
      'If you turn this on, TalkQTE reads which repeating Google Calendar event a meeting belongs to and keeps a fingerprint of that event, not its ID or title, on this Mac. Turning it off removes the fingerprints; series you linked stay.';
    await expect(setting).toHaveAccessibleDescription(words);
    await expect(section.getByText(words)).toBeVisible();
    await setting.scrollIntoViewIfNeeded();
    if (process.env.CALENDAR_SERIES_SHOTS)
      await page.screenshot({
        path: `${process.env.CALENDAR_SERIES_SHOTS}/setting-${width}-${test.info().project.name}.png`,
      });

    await page.evaluate(() => window.calendarSeriesTest.failNextWrite());
    await setting.click();
    await expect(section.getByRole('alert')).toHaveText(
      'The setting was not changed.',
    );
    await expect(setting).not.toBeChecked();

    await setting.check();
    await expect(setting).toBeChecked();
    expect(
      (await sent(page, 'set_suggest_calendar_series')).map(
        (call) => call.args.enabled,
      ),
    ).toEqual([true, true]);

    const nothing = { meetingIds: [], declined: false, linked: false };
    const held = () => page.evaluate(() => window.calendarSeriesTest.state());
    await earlier(page, 2);
    await setting.uncheck();
    await expect(setting).not.toBeChecked();
    expect(await held()).toEqual(nothing);
    expect(
      await page.evaluate(
        () => document.documentElement.scrollWidth - innerWidth,
      ),
    ).toBeLessThanOrEqual(0);

    // Reset settings goes back to undecided, and the switch shows it.
    await setting.check();
    await expect(setting).toBeChecked();
    await earlier(page, 2);
    await openSettingsSection(page, 'Privacy & setup');
    await page.getByRole('button', { name: 'Reset settings…' }).click();
    await page.waitForTimeout(SETTLED_MS);
    await page
      .getByRole('button', { name: 'Reset settings', exact: true })
      .click();
    await expect(
      page.getByText('Settings are back to their defaults.'),
    ).toBeAttached();
    expect(await held()).toEqual(nothing);
    await openSettingsSection(page, 'Capture & prompts');
    await expect(setting).not.toBeChecked();

    // And the saved meetings no longer ask.
    await openSaved(page, new RegExp(`^${SERIES}`));
    await expect(
      page.getByRole('button', { name: 'Link meetings', exact: true }),
    ).toBeVisible();
    await expect(row(page)).toHaveCount(0);
  });
}

for (const width of [390, 1320])
  test(`setting: an answer that could not be read says what happens to earlier ones, until there is an answer, at ${width}`, async ({
    page,
  }) => {
    await page.setViewportSize({ width, height: 880 });
    await open(page, '&dcMode=connected&series=unread');
    await openCalendarSettings(page);
    const section = page.getByRole('region', { name: 'Connected calendars' });
    const setting = section.getByRole('checkbox', {
      name: 'Suggest a series for repeating meetings',
    });
    const words =
      'TalkQTE could not read whether this was on, so it is off for now. Any earlier answers about repeating meetings are removed if you turn it on, or the next time TalkQTE opens after saving a changed setting. Series you linked stay.';
    const said = section.getByText(words);
    await expect(said).toBeVisible();
    await expect(setting).not.toBeChecked();
    await expect(setting).toBeEnabled();
    // Heard with the switch, before it is pressed.
    await expect(setting).toHaveAccessibleDescription(
      new RegExp(`^${words.replaceAll('.', '\\.')} If you turn this on, `),
    );
    await setting.scrollIntoViewIfNeeded();
    if (process.env.CALENDAR_SERIES_SHOTS)
      await page.screenshot({
        path: `${process.env.CALENDAR_SERIES_SHOTS}/unread-${width}-${test.info().project.name}.png`,
      });
    expect(
      await page.evaluate(
        () => document.documentElement.scrollWidth - innerWidth,
      ),
    ).toBeLessThanOrEqual(0);

    // A refused change answers nothing, so it is still true.
    await page.evaluate(() => window.calendarSeriesTest.failNextWrite());
    await setting.click();
    await expect(section.getByRole('alert')).toHaveText(
      'The setting was not changed.',
    );
    await expect(said).toBeVisible();

    await setting.check();
    await expect(said).toHaveCount(0);
    await setting.uncheck();
    await expect(setting).not.toBeChecked();
    await expect(said).toHaveCount(0);
  });

test('setting: after Reset settings no answer is unread any more', async ({
  page,
}) => {
  await open(page, '&dcMode=connected&series=unread');
  await openCalendarSettings(page);
  const said = page.getByText('could not read whether this was on');
  await expect(said).toBeVisible();
  await openSettingsSection(page, 'Privacy & setup');
  await page.getByRole('button', { name: 'Reset settings…' }).click();
  await page.waitForTimeout(SETTLED_MS);
  await page
    .getByRole('button', { name: 'Reset settings', exact: true })
    .click();
  await expect(
    page.getByText('Settings are back to their defaults.'),
  ).toBeAttached();
  await openSettingsSection(page, 'Capture & prompts');
  await expect(
    page.getByRole('checkbox', {
      name: 'Suggest a series for repeating meetings',
    }),
  ).not.toBeChecked();
  await expect(said).toHaveCount(0);
});

test('setting: not shown without a Google account', async ({ page }) => {
  await open(page, '&series=unread');
  await openCalendarSettings(page);
  await expect(
    page.getByRole('region', { name: 'Connected calendars' }),
  ).toBeVisible();
  await expect(
    page.getByRole('checkbox', {
      name: 'Suggest a series for repeating meetings',
    }),
  ).toHaveCount(0);
  await expect(
    page.getByText('could not read whether this was on'),
  ).toHaveCount(0);
});
