// Settings clarity pass: consent, cost and destination stay visible beside
// the control they govern; storage paths, limits, requested permissions and
// bundle-identifier detail move into keyboard-reachable disclosures.
// Fictional stand-in fixtures only; no provider, calendar or camera is used.
import { expect, test, type Page } from '@playwright/test';
import { standIn } from './fixtures/stand-in';

async function openSection(page: Page, label: string) {
  await page.getByRole('button', { name: 'Settings', exact: true }).click();
  await page
    .getByRole('navigation', { name: 'Settings sections' })
    .getByRole('link', { name: label, exact: true })
    .click();
}

async function openDirectCalendar(page: Page) {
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
  await page.goto('/?dcMode=connected&live&keys=set');
  await page.waitForFunction(() => !!window.directCalendarTest);
}

async function noHorizontalOverflow(page: Page) {
  expect(
    await page.evaluate(
      () => document.documentElement.scrollWidth > window.innerWidth,
    ),
  ).toBe(false);
}

for (const [size, width, height] of [
  ['desktop', 1280, 900],
  ['narrow', 390, 844],
] as const) {
  test.describe(size, () => {
    test.use({ viewport: { width, height } });

    test('call detection keeps auto-start destinations beside the checkbox and folds bundle detail', async ({
      page,
    }) => {
      await standIn(page, '/?live');
      await openSection(page, 'Capture & prompts');
      const setting = page.getByRole('region', { name: 'When a call starts' });

      const autoStart = setting.getByRole('checkbox', {
        name: 'Start automatically when a call begins',
      });
      await expect(autoStart).toHaveAccessibleDescription(
        'Off by default. When a known call app or browser uses your mic, TalkQTE can start without asking. It sends your mic and macOS system audio (all apps except TalkQTE) to Deepgram for transcription. It sends transcript lines, cues, the live list if enabled and any session name to Anthropic. TalkQTE can miss the end of a call and keep sending data. Choose Stop live session in the notebook or Stop session… in the menu bar, then confirm in the notebook.',
      );
      await expect(
        setting.getByRole('checkbox', {
          name: 'Offer in the companion when a call seems to start',
        }),
      ).toHaveAccessibleDescription(
        'On by default. The offer itself captures nothing. Choose Start to begin a session.',
      );

      const more = setting.locator('details.settings-more');
      const summary = more.locator('summary');
      await expect(summary).toHaveText('More about call detection');
      await expect(more).not.toHaveAttribute('open', '');
      await expect(setting.getByText(/bundle identifier/)).toBeHidden();

      await summary.focus();
      await expect(summary).toHaveCSS('outline-width', '3px');
      await page.keyboard.press('Enter');
      await expect(more).toHaveAttribute('open', '');
      await expect(
        setting.getByText(/bundle identifier/).first(),
      ).toBeVisible();
      await expect(more).toContainText(
        'the companion bar shows Live and has no Stop button',
      );
      await noHorizontalOverflow(page);
      if (size === 'narrow') {
        expect((await summary.boundingBox())!.height).toBeGreaterThanOrEqual(
          44,
        );
      }

      // The Apple Calendar agenda keeps its privacy line visible and folds limits.
      const agenda = page.getByRole('region', {
        name: 'Notebook Calendar agenda',
      });
      await expect(agenda).toContainText(
        'Never uploads your calendar or reads attendees.',
      );
      await expect(agenda.getByText(/10,000 scanned items/)).toBeHidden();
      await agenda.getByText('Agenda details and limits').click();
      await expect(agenda.getByText(/10,000 scanned items/)).toBeVisible();
      await noHorizontalOverflow(page);
    });

    test('connected calendars say read-only once, at the top, and keep requested scopes one step away', async ({
      page,
    }) => {
      await openDirectCalendar(page);
      await openSection(page, 'Capture & prompts');
      const section = page.getByRole('region', { name: 'Connected calendars' });
      await expect(
        section.getByText(/in your browser with read-only access/),
      ).toHaveCount(1);
      const google = page.locator('[data-direct-provider="google"]');
      // The privacy line is not repeated on each provider card.
      await expect(google.locator('.dc-provider-scope')).toHaveCount(0);
      await expect(google.getByText(/openid, email/)).toBeHidden();
      const summary = google.getByText('Permissions requested', {
        exact: true,
      });
      await summary.focus();
      await page.keyboard.press('Enter');
      await expect(google.getByText(/openid, email/)).toBeVisible();

      const outlook = page.locator('[data-direct-provider="microsoft"]');
      await expect(outlook.getByText(/User\.Read/)).toBeHidden();
      await expect(page.locator('.dc-root')).not.toContainText(
        'honors provider retry delays',
      );
      await noHorizontalOverflow(page);
    });

    test('meetings retention and the storage path open from one disclosure', async ({
      page,
    }) => {
      await standIn(page, '/?live');
      await openSection(page, 'Meetings & storage');
      const section = page.getByRole('region', { name: 'Meetings' });
      await expect(section).toContainText('never keys');
      await expect(section).toContainText(
        'Text from the meeting window is saved too if Read the meeting window is on.',
      );
      await expect(section).toContainText(
        'Audio is saved only when Keep a local audio recording of each session is on',
      );
      await expect(section).toContainText(
        'backups such as Time Machine may keep copies after you delete them.',
      );
      const path = section.getByText(
        '~/Library/Application Support/com.talkqte.desktop/meetings',
      );
      await expect(path).toBeHidden();
      await section.getByText('What is saved and where').click();
      await expect(path).toBeVisible();
      await noHorizontalOverflow(page);
    });
  });
}

/** The headings a screen reader lists in the open section, as `level name`. */
function outline(page: Page) {
  return page
    .getByRole('main')
    .getByRole('heading')
    .evaluateAll((nodes) =>
      nodes.map(
        (node) =>
          `${node.getAttribute('aria-level') ?? node.tagName.slice(1)} ${(node.textContent ?? '').replace(/\s+/g, ' ').trim()}`,
      ),
    );
}

test('each Settings section reads as one outline: section, then setting or group, then what is inside it', async ({
  page,
}) => {
  await standIn(page, '/?live&keys=set');
  const expected: Record<string, string[]> = {
    'Providers & keys': [
      '3 Your API keys',
      '4 Transcription',
      '4 Cues & meeting notes',
      '4 Deepgram',
      '4 ElevenLabs',
      '4 Anthropic',
      '4 OpenAI',
      '4 Gemini',
      '3 Permissions',
      '3 Live transcription',
    ],
    'Cues & companion': [
      '3 Your name',
      '3 Mentioned you',
      '3 Cue text size',
      '3 Cue timing',
      '3 Requests to your cue service',
      '3 Show the companion',
      '3 Companion position',
    ],
    'Capture & prompts': [
      '3 Local device checks',
      '4 Microphone check',
      '4 Camera check',
      '3 Keep a local audio recording of each session',
      '3 Read the meeting window',
      '3 Check what Google Meet shows',
      '3 When a call starts',
      '3 Menu bar and login',
      '3 Calendars',
      '4 Connected calendars',
      '4 Meeting prompts',
      '4 Notebook Calendar agenda',
    ],
    'Meetings & storage': ['3 Meetings', '3 AI apps'],
    Integrations: [
      '3 Granola & Fireflies Context Integrations',
      '4 Granola',
      '4 Fireflies',
      '4 Outbound Cues & Embedded Vendor Display',
      '5 Outbound selected cues to vendor knowledge base',
      '5 Embedded live cues inside Granola & Fireflies',
    ],
    'Privacy & setup': [
      '3 Your data',
      '3 Setup walkthrough',
      '3 Panel sizes',
      '3 Saved settings',
      '3 Updates',
      '4 Build details',
      '3 Diagnostics',
    ],
  };
  for (const [section, settings] of Object.entries(expected)) {
    await openSection(page, section);
    if (section === 'Integrations')
      await page.getByText('Planned, not built: sharing cues').click();
    await expect
      .poll(() => outline(page), { message: section })
      .toEqual(['1 Settings', `2 ${section}`, ...settings]);
  }
});

test('connected calendar accounts sit under Connected calendars in the outline', async ({
  page,
}) => {
  await openDirectCalendar(page);
  await openSection(page, 'Capture & prompts');
  const calendars = page.getByRole('region', { name: 'Connected calendars' });
  for (const [name, level] of [
    ['Connected calendars', 4],
    ['Google Calendar', 5],
    ['Microsoft Outlook', 5],
    ['Connected accounts', 5],
    ['alex@northwind.example', 6],
  ] as const)
    await expect(
      calendars.getByRole('heading', { name, exact: true, level }),
    ).toBeVisible();
});

for (const width of [390, 1320, 1800])
  test(`a standalone switch sits beside the heading it controls at ${width}px`, async ({
    page,
  }) => {
    await page.setViewportSize({ width, height: 1000 });
    await standIn(page, '/?live&keys=set');
    // The time check row is hidden in this build; show it to place its switch.
    await page.evaluate(() =>
      window.liveTest.publish({ timeCheckAvailable: true } as never),
    );
    for (const [section, names] of [
      [
        'Cues & companion',
        [
          'Mentioned you',
          'Time check near the end of calendar meetings',
          'Show the companion',
        ],
      ],
      ['Capture & prompts', ['Keep a local audio recording of each session']],
    ] as const) {
      await openSection(page, section);
      for (const name of names) {
        // The words themselves, not the box around them.
        const words = await page
          .getByRole('heading', { name, exact: true })
          .evaluate((node) => {
            const range = document.createRange();
            range.selectNodeContents(node);
            const { right, top, bottom } = range.getBoundingClientRect();
            return { right, top, bottom };
          });
        const box = (await page
          .getByRole('switch', { name, exact: true })
          .boundingBox())!;
        const gap = box.x - words.right;
        expect(gap, name).toBeGreaterThanOrEqual(8);
        expect(gap, name).toBeLessThanOrEqual(24);
        const middle = box.y + box.height / 2;
        expect(middle, name).toBeGreaterThan(words.top);
        expect(middle, name).toBeLessThan(words.bottom);
      }
    }
    // Selects and the name field keep one shared column.
    await openSection(page, 'Cues & companion');
    const fields = [];
    for (const field of [
      page.getByLabel('Name', { exact: true }),
      page.getByLabel('Size', { exact: true }),
      page.getByLabel('Cue timing', { exact: true }),
      page.getByLabel('Position', { exact: true }),
    ]) {
      const { x, width: wide } = (await field.boundingBox())!;
      fields.push([Math.round(x), Math.round(wide)]);
    }
    for (const field of fields) expect(field).toEqual(fields[0]);
    if (width > 760) expect(fields[0][1]).toBe(224);
    await noHorizontalOverflow(page);
  });

test('Reset settings moves focus to Keep them and returns it when kept', async ({
  page,
}) => {
  await standIn(page, '/');
  await openSection(page, 'Privacy & setup');
  const section = page.getByRole('region', { name: 'Saved settings' });
  const ask = section.getByRole('button', { name: 'Reset settings…' });
  const askBox = (await ask.boundingBox())!;
  // A plain button, not stretched across the control column.
  expect(askBox.width).toBeLessThan(200);
  await ask.focus();
  await page.keyboard.press('Enter');
  const keep = section.getByRole('button', { name: 'Keep them' });
  await expect(keep).toBeFocused();
  await page.keyboard.press('Enter');
  await expect(
    section.getByRole('button', { name: 'Reset settings…' }),
  ).toBeFocused();
});

test('a rejected key test names the recovery step instead of repeating the badge', async ({
  page,
}) => {
  await standIn(page, '/?live&keys=set');
  await page.evaluate(() =>
    window.providerKeysTest.setTestOutcome('anthropic', 'rejected'),
  );
  await openSection(page, 'Providers & keys');
  const anthropic = page.getByRole('form', { name: 'Anthropic', exact: true });
  const configure = anthropic.getByRole('button', {
    name: 'Configure Anthropic key',
  });
  if (await configure.isVisible()) await configure.click();
  await anthropic.getByRole('button', { name: 'Test key' }).click();
  await expect(anthropic.getByRole('status').last()).toHaveText(
    'Anthropic rejected the key. Paste a new key above and press Save key.',
  );
});

test('Capture & prompts names each setting once, keeps the menu bar beside call detection and ties help to its checkbox', async ({
  page,
}) => {
  await standIn(page, '/?live');
  await openSection(page, 'Capture & prompts');
  const group = page.locator('#settings-capture');

  // The device checks are one named group; a single setting carries its own
  // heading with no label above repeating it.
  await expect(
    group.getByRole('group', { name: 'Local device checks' }),
  ).toBeVisible();
  for (const repeated of ['Audio recording', 'Call detection', 'Desktop app'])
    await expect(
      group.locator('.settings-subgroup-label', { hasText: repeated }),
    ).toHaveCount(0);

  // Keeping running in the menu bar exists so call detection keeps working,
  // so it follows When a call starts and comes before the Calendars group.
  const order = await group
    .locator(
      '#call-prompt-setting, #menu-bar-setting, #settings-calendars, #record-audio-title',
    )
    .evaluateAll((nodes) => nodes.map((node) => node.id));
  expect(order).toEqual([
    'record-audio-title',
    'call-prompt-setting',
    'menu-bar-setting',
    'settings-calendars',
  ]);

  const menuBar = group.getByRole('region', { name: 'Menu bar and login' });
  await expect(
    menuBar.getByRole('checkbox', {
      name: 'Keep running in the menu bar when the notebook is closed',
    }),
  ).toHaveAccessibleDescription(/so call detection keeps running/);
  await expect(
    menuBar.getByRole('checkbox', { name: 'Open at login' }),
  ).toHaveAccessibleDescription('Off by default. macOS keeps this setting.');

  // The first setting after the check cards sits a group's distance below
  // them, not pressed against the camera card.
  const cards = await group
    .getByRole('group', { name: 'Local device checks' })
    .boundingBox();
  const recording = await group
    .getByRole('heading', {
      name: 'Keep a local audio recording of each session',
    })
    .boundingBox();
  expect(recording!.y - (cards!.y + cards!.height)).toBeGreaterThanOrEqual(32);
});
