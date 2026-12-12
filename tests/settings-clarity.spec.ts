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
        /sends your mic and macOS system audio to Deepgram and recent lines to Anthropic until the call ends or you stop the session in the notebook or the menu bar/,
      );
      await expect(
        setting.getByRole('checkbox', {
          name: 'Offer in the companion when a call seems to start',
        }),
      ).toHaveAccessibleDescription(/nothing is captured until you press it/);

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
        section.getByText('Read-only schedule metadata only.'),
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

test('Reset settings moves focus to Keep them and returns it when kept', async ({
  page,
}) => {
  await standIn(page, '/');
  await openSection(page, 'Meetings & storage');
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
