// Where each setting is, and how little of it has to be read: the chosen
// option's own line, one name for Apple Calendar, and long explanations one
// press away with what matters before switching something on still in view.
// Fictional data only.
import { expect, test, type Locator, type Page } from '@playwright/test';
import { standIn } from './fixtures/stand-in';

const nav = (page: Page) =>
  page.getByRole('navigation', { name: 'Settings sections' });

async function openSection(page: Page, label: string) {
  await page.getByRole('button', { name: 'Settings', exact: true }).click();
  await nav(page).getByRole('link', { name: label, exact: true }).click();
}

async function openCalendars(page: Page, query: string) {
  await page.route(/:\d+\/(\?.*)?$/, async (route) => {
    if (route.request().resourceType() !== 'document') return route.continue();
    const response = await route.fetch();
    await route.fulfill({
      response,
      body: (await response.text()).replace(
        '/src/main.tsx',
        '/tests/fixtures/native-direct-calendar.ts',
      ),
    });
  });
  await page.goto(`/?${query}&live&keys=set`);
  await page.waitForFunction(() => !!window.directCalendarTest);
  await openSection(page, 'Capture & prompts');
}

const noOverflow = async (page: Page) =>
  expect(
    await page.evaluate(
      () => document.documentElement.scrollWidth - innerWidth,
    ),
  ).toBeLessThanOrEqual(0);

/** Tabs on from `first` and lists the words of each control reached. */
async function tabbing(first: Locator, count: number, browserName: string) {
  const { keyboard } = first.page();
  // Safari on a Mac tabs to every control only with Option.
  const key =
    browserName === 'webkit' && process.platform === 'darwin'
      ? 'Alt+Tab'
      : 'Tab';
  const reached: string[] = [];
  await first.focus();
  for (let step = 0; step < count; step++) {
    await keyboard.press(key);
    reached.push(
      await first.page().evaluate(() => {
        const at = document.activeElement as HTMLInputElement;
        return (at.labels?.[0] ?? at).textContent!.trim();
      }),
    );
  }
  return reached;
}

const RESUMED =
  'Resuming a saved meeting updates it when the session ends, unless it was deleted.';
const AFTER = {
  auto: `Saves each new meeting that has transcript lines or notes. An unencrypted recovery copy is written during the session. ${RESUMED}`,
  ask: `Asks whether to keep each new meeting. An unencrypted recovery copy is written during the session and can stay after it. End and save or Stop & save saves without asking. So can leaving “Call ended” or “No final transcript lines” unanswered on macOS. ${RESUMED}`,
  off: `Saves no new meetings and writes no recovery copy during the session. You can still save with End and save or Stop & save. Leaving “Call ended” or “No final transcript lines” unanswered on macOS can also save. ${RESUMED}`,
};

test('After a live session ends shows only the chosen option’s line and announces a change once', async ({
  page,
}) => {
  await standIn(page, '/?live&keys=set');
  await openSection(page, 'Meetings & storage');
  const section = page.getByRole('region', { name: 'Meetings' });
  const choice = section.getByLabel('After a live session ends');
  const line = section.getByRole('status');
  await expect(line).toHaveText(AFTER.auto);

  // What each live region on the page says from here on.
  await page.evaluate(() => {
    const said: string[] = [];
    Object.assign(window, { said });
    const live = '[role="status"], [role="alert"], [aria-live]';
    new MutationObserver((changes) => {
      const regions = new Set<Element>();
      for (const { target } of changes) {
        const at = target instanceof Element ? target : target.parentElement;
        const region = at?.closest(live);
        if (region) regions.add(region);
      }
      for (const region of regions) said.push(region.textContent ?? '');
    }).observe(document.body, {
      subtree: true,
      childList: true,
      characterData: true,
    });
  });
  for (const [mode, others] of [
    ['ask', ['auto', 'off']],
    ['off', ['auto', 'ask']],
    ['auto', ['ask', 'off']],
  ] as const) {
    await page.evaluate(() => {
      (window as unknown as { said: string[] }).said.length = 0;
    });
    await choice.selectOption(mode);
    await expect(line).toHaveText(AFTER[mode]);
    await expect(choice).toBeEnabled();
    await expect(choice).toHaveAccessibleDescription(AFTER[mode]);
    for (const other of others)
      await expect(section).not.toContainText(AFTER[other].split('. ')[0]);
    await page.waitForTimeout(100);
    expect(
      await page.evaluate(() => (window as unknown as { said: string[] }).said),
    ).toEqual([AFTER[mode]]);
  }

  // What is true of every option is one press away.
  const failed = section.getByText(/If a save fails, an unencrypted recovery/);
  await expect(failed).toBeHidden();
  await section.getByText('What is saved and where').click();
  await expect(failed).toBeVisible();
});

test('what cue requests carry is chosen in Cues & companion, between timing and the companion', async ({
  page,
  browserName,
}) => {
  await standIn(page, '/?live&keys=set');
  await openSection(page, 'Cues & companion');
  expect(
    await tabbing(
      page.getByLabel('Cue timing', { exact: true }),
      6,
      browserName,
    ),
  ).toEqual([
    'Send a running list of earlier key lines',
    'What is sent',
    "Join each speaker's split lines",
    'Keep a quiet live list',
    'What is sent',
    'Show the companion',
  ]);
  const requests = page.getByRole('region', {
    name: 'Requests to your cue service',
  });
  const list = requests.getByRole('checkbox', {
    name: 'Keep a quiet live list',
  });
  await expect(list).toHaveAccessibleDescription(
    /About once a minute, a separate request.*labelled only Speaker/,
  );

  await openSection(page, 'Providers & keys');
  const providers = page.locator('#settings-providers');
  await expect(providers).not.toContainText('running list');
  await expect(providers).not.toContainText('split lines');
  await expect(providers).not.toContainText('quiet live list');
});

test('the cue service and what its requests carry do not undo each other, and Reset settings reads both again', async ({
  page,
}) => {
  await standIn(page, '/?live&keys=set');
  await openSection(page, 'Cues & companion');
  const running = page.getByRole('checkbox', {
    name: 'Send a running list of earlier key lines',
  });
  await running.click();
  await expect(running).not.toBeChecked();
  await openSection(page, 'Providers & keys');
  const service = page.getByLabel('Cue & notes provider', { exact: true });
  await service.selectOption('openai');
  await expect(service).toBeEnabled();
  await expect(service).toHaveValue('openai');
  await openSection(page, 'Cues & companion');
  await expect(running).not.toBeChecked();
  await page.getByRole('checkbox', { name: 'Keep a quiet live list' }).click();
  await expect(
    page.getByText('Live list off from the next live session.'),
  ).toBeVisible();
  await openSection(page, 'Providers & keys');
  await expect(service).toHaveValue('openai');
  expect(
    await page.evaluate(() => {
      const { cueProvider, cueRunningList, liveList } =
        window.providerKeysTest.preferences();
      return { cueProvider, cueRunningList, liveList };
    }),
  ).toEqual({ cueProvider: 'openai', cueRunningList: false, liveList: false });

  // As if the settings file were gone: the page reads the choices again.
  await page.evaluate(() => window.providerKeysTest.setLiveList(true));
  await openSection(page, 'Privacy & setup');
  await page.getByRole('button', { name: 'Reset settings…' }).click();
  await page.waitForTimeout(650);
  await page
    .getByRole('button', { name: 'Reset settings', exact: true })
    .click();
  await expect(
    page.getByText('Settings are back to their defaults.'),
  ).toBeAttached();
  await openSection(page, 'Cues & companion');
  await expect(
    page.getByRole('checkbox', { name: 'Keep a quiet live list' }),
  ).toBeChecked();
});

test('panel sizes and saved settings are in Privacy & setup, before Updates', async ({
  page,
  browserName,
}) => {
  await page.addInitScript(() => {
    Object.assign(window, {
      standInSavedSettings: { panels: { sidebarWidth: 320, notesRatio: 0.6 } },
    });
  });
  await standIn(page, '/?live&keys=set');
  await openSection(page, 'Privacy & setup');
  expect(
    await tabbing(
      page.getByRole('button', { name: 'Set up TalkQTE again' }),
      3,
      browserName,
    ),
  ).toEqual([
    'Reset panel sizes',
    'Reset settings…',
    'Check for updates on launch',
  ]);
  await openSection(page, 'Meetings & storage');
  await expect(page.locator('#settings-meetings')).not.toContainText(
    /Panel sizes|Saved settings/,
  );
});

test('Settings says Apple Calendar, and Meeting prompts for what it holds', async ({
  page,
}) => {
  await standIn(page, '/?live&keys=set');
  await openSection(page, 'Capture & prompts');
  const settings = page.locator('.settings-page');
  await expect(settings).not.toContainText('macOS Calendar');
  await expect(settings).not.toContainText('call prompts');
  const prompts = page.getByRole('region', { name: 'Meeting prompts' });
  const option = prompts.getByRole('checkbox', {
    name: 'Use Apple Calendar for upcoming meetings',
  });
  // The link lands on the option it names.
  await page
    .getByRole('button', { name: 'Go to the Apple Calendar option' })
    .click();
  await expect(option).toBeFocused();
  await expect(option).toBeInViewport();
});

for (const width of [390, 1320]) {
  test(`Connected calendars says what is read in one line and the rest under Details at ${width}px`, async ({
    page,
  }) => {
    await page.setViewportSize({ width, height: 900 });
    await openCalendars(page, 'dcMode=readyEmpty&dcConfigured=google');
    const section = page.getByRole('region', { name: 'Connected calendars' });
    await expect(
      section.getByText(
        'Sign in to Google Calendar in your browser with read-only access. TalkQTE reads titles, times and meeting links, and attendees only for a meeting you prepare; never descriptions.',
      ),
    ).toBeVisible();
    const rest = [
      'Add up to 8 work or personal accounts and choose which calendars appear on Notebook Home. TalkQTE keeps them up to date by itself.',
      'TalkQTE reads upcoming titles, times and recognized meeting links across a 31-day window, never descriptions. Attendee names and email domains are read only for a Google Calendar meeting you prepare, to suggest speaker sides. For Google Calendar events that repeat, TalkQTE also reads which repeating event each belongs to, only to offer linking your saved meetings.',
      'Connecting a calendar never starts audio capture or shares calendar data with AI cue models.',
    ];
    for (const text of rest) await expect(section.getByText(text)).toBeHidden();
    await section.getByText('Details', { exact: true }).focus();
    await page.keyboard.press('Enter');
    for (const text of rest)
      await expect(section.getByText(text)).toBeVisible();
    await noOverflow(page);
  });

  test(`the Google Meet check says what Check reads in one line and the rest under Details at ${width}px`, async ({
    page,
  }) => {
    await page.setViewportSize({ width, height: 900 });
    await standIn(page, '/?live&keys=set');
    await openSection(page, 'Capture & prompts');
    const section = page.getByRole('region', {
      name: 'Check what Google Meet shows',
    });
    await expect(
      section.getByLabel('A name shown in the call'),
    ).toHaveAccessibleDescription(
      'During a Meet call in Chrome, type a name shown in the call and press Check. TalkQTE then reads that page’s text; nothing is saved, sent or logged.',
    );
    const rest = section.getByText(
      'A one-time check for a planned feature: naming speakers from the names Google Meet shows. TalkQTE reads the text of the Meet page in Chrome’s front window twice, 8 seconds apart, including chat and captions if they are showing. It tells you only whether that name was there, whether anything changed, and how long it took. Nothing is read unless you press Check. It needs the macOS Accessibility permission and is not available during a live session.',
    );
    await expect(rest).toBeHidden();
    await section.getByText('Details', { exact: true }).focus();
    await page.keyboard.press('Enter');
    await expect(rest).toBeVisible();
    await noOverflow(page);
  });
}
