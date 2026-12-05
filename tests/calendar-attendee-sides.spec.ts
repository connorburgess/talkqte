// Speaker sides from a prepared Google Calendar meeting's attendees (#662).
// Fictional fixtures only: no Google account, calendar, attendee, microphone,
// provider or network request. Which speaker matches which attendee, the
// personal-domain rule and the attendee read itself are native and covered by
// the Rust tests; these tests check what the notebook offers and sends for the
// native replies, and that the UI prepares meetings the way the native gate
// expects (a Google event key, an Apple Calendar key, or no meeting).
import AxeBuilder from '@axe-core/playwright';
import { expect, test, type Page } from '@playwright/test';
import type {} from './fixtures/native-microphone';
import type {} from './fixtures/native-attendee-sides';
import type { SpeakerNameProposal } from '../src/lib/types';

// The fictional attendees of docs/calendar-attendee-sides.md ("Ben Ortiz" at
// example.com, the doc account's domain; "Cleo Ruiz" at example.org). The native
// side holds them for matching only and never sends them to the window, so
// no surname or domain may appear anywhere in the notebook.
const ATTENDEE_ONLY = ['Ortiz', 'Ruiz', 'example.com', 'example.org'];

const intros = [
  {
    id: 'ben-intro',
    speaker: 'Speaker 1',
    speakerId: 0,
    atMs: 12_000,
    text: 'Hi, Ben here from the launch team.',
  },
  {
    id: 'cleo-intro',
    speaker: 'Speaker 2',
    speakerId: 1,
    atMs: 20_000,
    text: 'And this is Cleo, joining from the partner side.',
  },
  {
    id: 'kai-intro',
    speaker: 'Speaker 3',
    speakerId: 2,
    atMs: 28_000,
    text: 'My name is Kai.',
  },
];

// A teammate (same domain as the account), an external guest (another
// domain), and a speaker with no attendee match.
const proposals: SpeakerNameProposal[] = [
  {
    id: 'ben',
    speakerId: 0,
    name: 'Ben',
    conflicted: false,
    side: 'ours',
    sources: [{ id: 'ben-intro', atMs: 12_000, text: intros[0].text }],
  },
  {
    id: 'cleo',
    speakerId: 1,
    name: 'Cleo',
    conflicted: false,
    side: 'theirs',
    sources: [{ id: 'cleo-intro', atMs: 20_000, text: intros[1].text }],
  },
  {
    id: 'kai',
    speakerId: 2,
    name: 'Kai',
    conflicted: false,
    sources: [{ id: 'kai-intro', atMs: 28_000, text: intros[2].text }],
  },
];

async function open(page: Page, query = '') {
  // Before the fixture's 10:00 meeting, so it is never NOW.
  await page.clock.install({ time: new Date(2026, 11, 2, 9, 0, 0) });
  await page.emulateMedia({ reducedMotion: 'reduce' });
  await page.route(/:\d+\/(\?.*)?$/, async (route) => {
    if (route.request().resourceType() !== 'document') return route.continue();
    const response = await route.fetch();
    await route.fulfill({
      response,
      body: (await response.text()).replace(
        '/src/main.tsx',
        '/tests/fixtures/native-attendee-sides.ts',
      ),
    });
  });
  await page.goto(`/?dcMode=connected&live&keys=set${query}`);
  await page.waitForFunction(() => !!window.attendeeSidesTest);
  await expect(row(page, 'Northwind Q4 launch readiness')).toBeVisible();
}

const row = (page: Page, title: string) =>
  page.locator('.calendar-event-row', { hasText: title });

const offer = (page: Page, speaker: number) =>
  page.getByRole('complementary', {
    name: `Name suggestion for Speaker ${speaker}`,
  });

/** Prepares an agenda meeting (or none), starts, and offers the proposals. */
async function startWith(page: Page, title: string | null) {
  if (title) {
    await row(page, title).click();
    const panel = page.getByRole('group', { name: `Preparing ${title}` });
    await expect(
      page.getByRole('group', { name: `Preparing ${title}` }),
    ).toBeVisible();
    await expect
      .poll(() => selects(page))
      .toContainEqual(expect.objectContaining({ title }));
    await panel.getByRole('button', { name: 'Start live session' }).click();
  } else {
    await page
      .locator('.session-strip')
      .getByRole('button', { name: 'Start live session', exact: true })
      .click();
  }
  await expect
    .poll(() => page.evaluate(() => window.liveTest.session().status))
    .toBe('running');
  await page.evaluate(
    async ({ transcript, value }) => {
      await window.liveTest.publish({ transcript });
      await window.attendeeSidesTest.offer(value);
    },
    { transcript: intros, value: proposals },
  );
  await page.getByRole('tab', { name: /Transcript/ }).click();
  await expect(offer(page, 1)).toBeVisible();
}

const selects = (page: Page) =>
  page.evaluate(() =>
    window
      .directCalendarTest!.calls()
      .filter((call) => call.cmd === 'select_prepared_meeting')
      .map((call) => call.args),
  );

const decisions = (page: Page) =>
  page.evaluate(() => window.speakerNamesTest.decisions());

async function expectNoAttendeeData(page: Page) {
  const text = await page.locator('body').innerText();
  for (const value of ATTENDEE_ONLY) expect(text).not.toContain(value);
}

async function expectNoSideOffers(page: Page) {
  for (const speaker of [1, 2, 3]) {
    await expect(offer(page, speaker)).toBeVisible();
    await expect(
      offer(page, speaker).getByRole('button', {
        name: /^Use (Teammate|External)$/,
      }),
    ).toHaveCount(0);
    await expect(offer(page, speaker)).not.toContainText('attendee');
    await expect(
      offer(page, speaker).getByRole('button', {
        name: 'Use name',
        exact: true,
      }),
    ).toBeVisible();
  }
}

async function openSettings(page: Page) {
  await page.getByRole('button', { name: 'Settings', exact: true }).click();
  await page
    .getByRole('navigation', { name: 'Settings sections' })
    .getByRole('link', { name: 'Capture & prompts', exact: true })
    .click();
}

async function seriousViolations(page: Page, selector: string) {
  const report = await new AxeBuilder({ page })
    .include(selector)
    .withTags(['wcag2a', 'wcag2aa', 'wcag21aa', 'wcag22aa'])
    .analyze();
  return report.violations
    .filter((v) => ['serious', 'critical'].includes(v.impact ?? ''))
    .map(
      (v) => `${v.id}: ${v.nodes.map((n) => n.target.join(' ')).join(', ')}`,
    );
}

test('a prepared Google meeting offers Teammate and External beside the spoken name, applied only on click', async ({
  page,
}) => {
  await open(page);
  await startWith(page, 'Northwind Q4 launch readiness');
  // The native side reads attendees only for a Google event key.
  const [select] = await selects(page);
  expect(
    JSON.parse(String(select.occurrenceKey).slice('direct:'.length))[0],
  ).toBe('google');

  const teammate = offer(page, 1);
  await expect(teammate).toContainText('Use Ben for Speaker 1?');
  await expect(teammate).toContainText(
    'The prepared meeting has an attendee by this name from your organization.',
  );
  await expect(
    teammate.getByRole('button', { name: 'Use name', exact: true }),
  ).toBeVisible();
  await expect(
    teammate.getByRole('button', { name: 'Use Teammate', exact: true }),
  ).toBeVisible();
  await expect(
    teammate.getByRole('button', { name: 'Use External' }),
  ).toHaveCount(0);

  const external = offer(page, 2);
  await expect(external).toContainText('Use Cleo for Speaker 2?');
  await expect(external).toContainText(
    'The prepared meeting has an attendee by this name from another organization.',
  );
  await expect(
    external.getByRole('button', { name: 'Use External', exact: true }),
  ).toBeVisible();

  // No attendee match: the usual offer, no side.
  await expect(
    offer(page, 3).getByRole('button', { name: /^Use (Teammate|External)$/ }),
  ).toHaveCount(0);

  // Shown is not applied: every speaker keeps its label and nothing was sent.
  for (const speaker of [1, 2, 3])
    await expect(
      page
        .getByRole('button', { name: `Rename Speaker ${speaker}`, exact: true })
        .first(),
    ).toBeVisible();
  expect(await decisions(page)).toEqual([]);
  await expectNoAttendeeData(page);
  expect(await seriousViolations(page, '.speaker-name-suggestion')).toEqual([]);

  const session = await page.evaluate(() => window.liveTest.session().session);
  await teammate.getByRole('button', { name: 'Use Teammate' }).click();
  await expect(
    page.getByRole('button', { name: 'Rename Teammate', exact: true }).first(),
  ).toBeVisible();
  await expect(teammate).toHaveCount(0);
  // The other offer is untouched until its own click.
  await expect(
    external.getByRole('button', { name: 'Use External', exact: true }),
  ).toBeVisible();
  await expect(
    page.getByRole('button', { name: 'Rename Speaker 2', exact: true }).first(),
  ).toBeVisible();
  await external.getByRole('button', { name: 'Use External' }).click();
  await expect(
    page.getByRole('button', { name: 'Rename External', exact: true }).first(),
  ).toBeVisible();
  expect(await decisions(page)).toEqual([
    { session, candidateId: 'ben', accept: true, side: true },
    { session, candidateId: 'cleo', accept: true, side: true },
  ]);

  // The spoken name was offered, never applied; the attendee's never shown.
  await expect(
    page.getByRole('button', { name: 'Rename Ben', exact: true }),
  ).toHaveCount(0);
  await expectNoAttendeeData(page);

  // The rename chips offer only names already in use or said, never an
  // attendee's.
  await page
    .getByRole('button', { name: 'Rename Speaker 3', exact: true })
    .first()
    .click();
  await expect(
    page.getByRole('textbox', { name: 'Speaker 3 name' }),
  ).toBeFocused();
  const chips = await page
    .locator('.transcript-speaker-quick-chip')
    .allInnerTexts();
  expect(chips.length).toBeGreaterThan(0);
  expect([...new Set(chips)].sort()).toEqual(['External', 'Teammate']);
  await expectNoAttendeeData(page);
});

test('Use name keeps the spoken name; a conflicted or shared offer has no side button', async ({
  page,
}) => {
  await open(page);
  await startWith(page, 'Northwind Q4 launch readiness');
  await offer(page, 1)
    .getByRole('button', { name: 'Use name', exact: true })
    .click();
  await expect(
    page.getByRole('button', { name: 'Rename Ben', exact: true }).first(),
  ).toBeVisible();
  const session = await page.evaluate(() => window.liveTest.session().session);
  expect(await decisions(page)).toEqual([
    { session, candidateId: 'ben', accept: true },
  ]);

  await page.evaluate(async (value) => {
    await window.attendeeSidesTest.offer([
      { ...value[1], conflicted: true },
      { ...value[2], side: 'ours', sharedWith: [0] },
    ]);
  }, proposals);
  await expect(offer(page, 2)).toContainText('Different names appear');
  await expect(offer(page, 3)).toContainText('Name them yourself');
  for (const speaker of [2, 3]) {
    await expect(
      offer(page, speaker).getByRole('button', { name: /^Use / }),
    ).toHaveCount(0);
    await expect(offer(page, speaker)).not.toContainText('attendee');
  }
  await expectNoAttendeeData(page);
});

test('turning the setting off removes the side offers and keeps the name offers', async ({
  page,
}) => {
  await open(page);
  await startWith(page, 'Northwind Q4 launch readiness');
  await expect(
    offer(page, 1).getByRole('button', { name: 'Use Teammate' }),
  ).toBeVisible();

  await openSettings(page);
  const setting = page.getByRole('checkbox', {
    name: 'Suggest speaker sides from attendees',
  });
  await expect(setting).toBeChecked();
  await setting.uncheck();
  await expect(setting).not.toBeChecked();
  expect(await page.evaluate(() => window.attendeeSidesTest.held())).toEqual({
    prepared: false,
    session: false,
  });

  await page.getByRole('button', { name: 'Notebook', exact: true }).click();
  await page.getByRole('tab', { name: /Transcript/ }).click();
  await expectNoSideOffers(page);
  expect(await decisions(page)).toEqual([]);
});

test('setting: shown only with a Google account, on by default, saved, and says when it was not changed', async ({
  page,
}) => {
  await open(page);
  await openSettings(page);
  const section = page.getByRole('region', { name: 'Connected calendars' });
  const setting = section.getByRole('checkbox', {
    name: 'Suggest speaker sides from attendees',
  });
  await expect(setting).toBeChecked();
  await expect(setting).toHaveAccessibleDescription(
    /attendee names and email domains stay on this Mac and only suggest Teammate or External.*Nothing is applied until you choose it\. Turning this off clears them\./,
  );
  expect(await seriousViolations(page, '.dc-speaker-sides')).toEqual([]);

  await page.evaluate(() => window.attendeeSidesTest.failNextWrite());
  await setting.click();
  await expect(
    section
      .getByRole('alert')
      .filter({ hasText: 'The setting was not changed.' }),
  ).toBeVisible();
  await expect(setting).toBeChecked();
  await expect(setting).toBeEnabled();

  await setting.uncheck();
  await expect(setting).not.toBeChecked();
  await expect(section.getByRole('alert')).toHaveCount(0);
  await setting.check();
  await expect(setting).toBeChecked();
  expect(
    (await page.evaluate(() => window.attendeeSidesTest.calls()))
      .filter((call) => call.cmd === 'set_speaker_sides_from_attendees')
      .map((call) => call.args),
  ).toEqual([{ enabled: false }, { enabled: false }, { enabled: true }]);

  // Only Microsoft Outlook connected: no Google meeting to read, no setting.
  await page.evaluate(async () => {
    const status = window.directCalendarTest!.status();
    await window.directCalendarTest!.pushStatus({
      ...status,
      revision: status.revision + 1,
      accounts: status.accounts.filter(
        (account) => account.provider !== 'google',
      ),
      events: status.events.filter((event) => event.provider !== 'google'),
    });
  });
  await expect(setting).toHaveCount(0);
});

test('setting off before preparing: a Google meeting offers no side', async ({
  page,
}) => {
  await open(page, '&sides=off');
  await startWith(page, 'Northwind Q4 launch readiness');
  await expectNoSideOffers(page);
  await expectNoAttendeeData(page);
});

test('a Microsoft Outlook meeting offers no side', async ({ page }) => {
  await open(page);
  await startWith(page, 'Solstice partner architecture review');
  const [select] = await selects(page);
  expect(
    JSON.parse(String(select.occurrenceKey).slice('direct:'.length))[0],
  ).toBe('microsoft');
  await expectNoSideOffers(page);
  await expectNoAttendeeData(page);
});

test('an ad-hoc session offers no side, even after a Google meeting was prepared', async ({
  page,
}) => {
  await open(page);
  await row(page, 'Northwind Q4 launch readiness').click();
  const panel = page.getByRole('group', {
    name: 'Preparing Northwind Q4 launch readiness',
  });
  await expect(panel).toBeVisible();
  await expect
    .poll(() => page.evaluate(() => window.attendeeSidesTest.held().prepared))
    .toBe(true);
  await panel.getByRole('button', { name: 'Unselect' }).click();
  await expect(panel).toHaveCount(0);
  await expect
    .poll(() => page.evaluate(() => window.attendeeSidesTest.held().prepared))
    .toBe(false);
  await startWith(page, null);
  await expectNoSideOffers(page);
  await expectNoAttendeeData(page);
});

test('an Apple Calendar meeting offers no side', async ({ page }) => {
  await open(page);
  await openSettings(page);
  await page
    .getByRole('checkbox', {
      name: 'Show Apple Calendar agenda on Notebook Home',
    })
    .check();
  await page.getByRole('button', { name: 'Notebook', exact: true }).click();
  await expect(row(page, 'Garden supply planning')).toBeVisible();
  await startWith(page, 'Garden supply planning');
  const [select] = await selects(page);
  expect(String(select.occurrenceKey).startsWith('direct:')).toBe(false);
  await expectNoSideOffers(page);
  await expectNoAttendeeData(page);
});
