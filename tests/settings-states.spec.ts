// Settings in the states a person meets when something is wrong: a choice that
// could not be read or saved, a check that is waiting, an update that waits.
// Fictional data only.
import { expect, test, type Locator, type Page } from '@playwright/test';
import { standIn, startLive } from './fixtures/stand-in';
import type {} from './fixtures/native-direct-calendar';
import type {} from './fixtures/native-screen-reading';

const REFUSED = 'Fictional refusal: nothing was saved.';

async function openSection(page: Page, label: string) {
  await page.getByRole('button', { name: 'Settings', exact: true }).click();
  await page
    .getByRole('navigation', { name: 'Settings sections' })
    .getByRole('link', { name: label, exact: true })
    .click();
}

/** These commands are refused from here on; no argument lets them through. */
const refuse = (page: Page, commands: string[]) =>
  page.evaluate(
    ([names, reason]) => {
      const app = window as unknown as {
        allowed?: (command: string, ...rest: unknown[]) => Promise<unknown>;
        __TAURI_INTERNALS__: {
          invoke: (command: string, ...rest: unknown[]) => Promise<unknown>;
        };
      };
      const invoke = (app.allowed ??= app.__TAURI_INTERNALS__.invoke);
      app.__TAURI_INTERNALS__.invoke = (command, ...rest) =>
        names.includes(command)
          ? Promise.reject(reason)
          : invoke(command, ...rest);
    },
    [commands, REFUSED] as const,
  );

const region = (page: Page, name: string) =>
  page.getByRole('region', { name, exact: true });

/** The colour a token has on this page, as the browser reports colours. */
const ink = (page: Page, token: string) =>
  page.evaluate((name) => {
    const probe = document.createElement('i');
    probe.style.color = `var(${name})`;
    document.body.append(probe);
    const { color } = getComputedStyle(probe);
    probe.remove();
    return color;
  }, token);

/** How far down inside `outer` the top of `inner` is, however the page has
 * scrolled. */
const below = async (outer: Locator, inner: Locator) => {
  const from = await outer.elementHandle();
  return inner.evaluate(
    (node, outer) =>
      node.getBoundingClientRect().top - outer!.getBoundingClientRect().top,
    from,
  );
};

const noOverflow = async (page: Page) =>
  expect(
    await page.evaluate(
      () => document.documentElement.scrollWidth - innerWidth,
    ),
  ).toBeLessThanOrEqual(0);

test.describe('on a touch screen', () => {
  test.use({ hasTouch: true, viewport: { width: 390, height: 844 } });

  test('the switch for reading the meeting window is a 44px target and a tap at its edge turns it off', async ({
    page,
  }) => {
    await page.addInitScript(() => {
      Object.assign(window, {
        standInScreenReading: { on: true, access: 'granted' },
      });
    });
    await standIn(page, '/?live&keys=set');
    await openSection(page, 'Capture & prompts');
    const toggle = page.getByRole('switch', {
      name: 'Read the meeting window',
      exact: true,
    });
    await expect(toggle).toBeChecked();
    const target = page.locator('label.switch-target', { has: toggle });
    const box = (await target.boundingBox())!;
    expect(box.width).toBeGreaterThanOrEqual(44);
    expect(box.height).toBeGreaterThanOrEqual(44);
    await target.tap({ position: { x: box.width - 3, y: box.height - 3 } });
    await expect(toggle).not.toBeChecked();
  });
});

test('a paused update names what it waits for', async ({ page }) => {
  await standIn(page, '/?live&keys=set');
  await openSection(page, 'Privacy & setup');
  const updates = region(page, 'Updates');
  const paused = updates.locator('.update-paused');
  await expect(
    updates.getByRole('button', { name: 'Check for updates' }),
  ).toBeEnabled();
  await expect(paused).toHaveCount(0);

  await page.evaluate(() =>
    window.microphoneTest.send({ status: 'listening', canStart: false }),
  );
  await expect(paused).toHaveText(
    'Update paused while the microphone is in use',
  );
  await page.evaluate(() =>
    window.microphoneTest.send({ status: 'off', canStart: true }),
  );
  await expect(paused).toHaveCount(0);
  await startLive(page);
  await expect(paused).toHaveText('Update paused until this session ends');
});

test('a copy that is not set up for updates never says one is paused', async ({
  page,
}) => {
  await page.addInitScript(() => {
    Object.assign(window, { standInUpdates: { configured: false } });
  });
  await standIn(page, '/?live&keys=set');
  await startLive(page);
  await openSection(page, 'Privacy & setup');
  const updates = region(page, 'Updates');
  await expect(updates).toContainText('Automatic updates are not set up');
  await expect(updates).not.toContainText('paused');
});

for (const width of [390, 1320])
  test.describe(`at ${width}px`, () => {
    test.use({ viewport: { width, height: 844 } });

    test('what cue requests carry is not shown as on when it could not be read', async ({
      page,
    }) => {
      await standIn(page, '/?live&keys=set');
      await refuse(page, ['provider_preferences']);
      await openSection(page, 'Cues & companion');
      const requests = region(page, 'Requests to your cue service');
      const why =
        'These can’t be changed just now: TalkQTE could not read them, so each may be on or off.';
      await expect(requests).toContainText(why);
      const boxes = requests.getByRole('checkbox');
      await expect(boxes).toHaveCount(3);
      for (const box of await boxes.all()) {
        await expect(box).not.toBeChecked();
        await expect(box).toBeDisabled();
        await expect(box).toHaveAccessibleDescription(
          new RegExp(`^${why.slice(0, 40)}`),
        );
      }
      await noOverflow(page);

      // Opened again once it can be read, each shows what is saved.
      await refuse(page, []);
      await page.getByRole('button', { name: 'Notebook', exact: true }).click();
      await openSection(page, 'Cues & companion');
      await expect(boxes.first()).toBeChecked();
      await expect(boxes.first()).toBeEnabled();
      await expect(requests).not.toContainText('could not read');
    });

    test('services and models that could not be read are not named as chosen', async ({
      page,
    }) => {
      await standIn(page, '/?live&keys=set');
      await refuse(page, [
        'provider_preferences',
        'transcription_provider',
        'transcription_language',
        'cue_usage',
      ]);
      await openSection(page, 'Providers & keys');
      const keys = region(page, 'Your API keys');
      await keys.getByText('Custom model ID & meeting notes model').click();
      const shown = (name: string) =>
        keys.getByLabel(name, { exact: true }).locator('option:checked');
      for (const name of [
        'Transcription provider',
        'Transcription language',
        'Cue & notes provider',
        'Cue model',
        'Model for meeting notes',
      ])
        await expect(shown(name), name).toHaveText('Could not be read');
      await expect(keys.getByText('Selected', { exact: true })).toHaveCount(0);
      await expect(keys).toContainText('TalkQTE could not read these choices.');
      await expect(keys).toContainText(
        'What this session used could not be read.',
      );
      await expect(keys).not.toContainText('No session has used');
      await noOverflow(page);

      // A service can still be chosen, and is then the one shown.
      await keys
        .getByLabel('Transcription provider', { exact: true })
        .selectOption('elevenlabs');
      await expect(shown('Transcription provider')).toHaveText('ElevenLabs');
      await expect(keys.getByText('Selected', { exact: true })).toHaveCount(1);
    });

    test('Meetings stays in Settings when how they are saved could not be read', async ({
      page,
    }) => {
      await standIn(page, '/?live&keys=set');
      await refuse(page, ['meeting_history_status']);
      await openSection(page, 'Meetings & storage');
      const meetings = region(page, 'Meetings');
      await expect(meetings).toContainText(
        'TalkQTE could not read how meetings are saved, so it can’t be changed just now.',
      );
      await expect(meetings.getByRole('combobox')).toHaveCount(0);
      await noOverflow(page);
    });

    test('a default model fits in its empty field', async ({ page }) => {
      await standIn(page, '/?live&keys=set');
      await openSection(page, 'Providers & keys');
      const keys = region(page, 'Your API keys');
      await keys.getByText('Custom model ID & meeting notes model').click();
      for (const provider of ['anthropic', 'openai', 'gemini']) {
        await keys
          .getByLabel('Cue & notes provider', { exact: true })
          .selectOption(provider);
        for (const name of [
          'Custom cue model ID (optional)',
          'Custom meeting notes model ID (optional)',
        ]) {
          const field = keys.getByLabel(name, { exact: true });
          await expect(field).toBeEnabled();
          await expect(field).toHaveAttribute('placeholder', /^\D/);
          const spare = await field.evaluate((input: HTMLInputElement) => {
            const style = getComputedStyle(input, '::placeholder');
            const pen = document.createElement('canvas').getContext('2d')!;
            pen.font = `${style.fontWeight} ${style.fontSize} ${style.fontFamily}`;
            const own = getComputedStyle(input);
            return (
              input.clientWidth -
              parseFloat(own.paddingLeft) -
              parseFloat(own.paddingRight) -
              pen.measureText(input.placeholder).width
            );
          });
          expect(spare, `${provider}: ${name}`).toBeGreaterThan(0);
        }
      }
    });
  });

test('saved meetings that could not be counted leave the setting and Delete all in place', async ({
  page,
}) => {
  await standIn(page, '/?live&keys=set');
  await refuse(page, ['kept_meetings']);
  await openSection(page, 'Meetings & storage');
  const meetings = region(page, 'Meetings');
  await expect(meetings.getByLabel('After a live session ends')).toHaveValue(
    'auto',
  );
  const remove = meetings.getByRole('button', { name: 'Delete all meetings…' });
  await expect(remove).toBeEnabled();
  await expect(remove).toHaveAccessibleDescription(
    'Your saved meetings could not be counted just now.',
  );
});

test('a refusal is drawn in the error ink', async ({ page }) => {
  await standIn(page, '/?live&keys=set');
  let danger = '';
  const isRefusal = async (alert: Locator) => {
    await expect(alert).toBeVisible();
    await expect(alert).toHaveCSS('color', danger);
  };
  await refuse(page, [
    'set_call_prompt',
    'set_calendar_prompts',
    'set_cue_running_list',
    'provider_keys_status',
    'check_for_updates',
  ]);
  await openSection(page, 'Providers & keys');
  danger = await ink(page, '--danger');
  await isRefusal(
    region(page, 'Your API keys')
      .getByRole('alert')
      .filter({ hasText: 'Your keys could not be read.' }),
  );
  await openSection(page, 'Cues & companion');
  const requests = region(page, 'Requests to your cue service');
  await requests.getByRole('checkbox').first().click();
  await isRefusal(requests.getByRole('alert'));
  await openSection(page, 'Privacy & setup');
  const updates = region(page, 'Updates');
  await updates.getByRole('button', { name: 'Check for updates' }).click();
  await isRefusal(updates.getByRole('alert'));
  await openSection(page, 'Capture & prompts');
  for (const name of ['When a call starts', 'Meeting prompts']) {
    await region(page, name).getByRole('checkbox').first().click();
    await isRefusal(region(page, name).getByRole('alert'));
  }
});

test('waiting for the microphone is not drawn as an error, and an error is', async ({
  page,
}) => {
  await standIn(page, '/?live&keys=set');
  await openSection(page, 'Capture & prompts');
  const microphone = region(page, 'Microphone');
  await page.evaluate(() =>
    window.microphoneTest.send({
      status: 'starting',
      canStart: false,
      message: 'Waiting for microphone audio…',
    }),
  );
  const message = microphone.getByText('Waiting for microphone audio…');
  await expect(message).toHaveCSS('color', await ink(page, '--muted'));
  await page.evaluate(() =>
    window.microphoneTest.send({
      status: 'error',
      canStart: true,
      message: 'The microphone stopped delivering audio.',
    }),
  );
  await expect(microphone.getByRole('alert')).toHaveCSS(
    'color',
    await ink(page, '--danger'),
  );
});

test('a camera check that only failed to open does not say it is not built', async ({
  page,
}) => {
  await standIn(page, '/?live&keys=set');
  await openSection(page, 'Capture & prompts');
  const camera = region(page, 'Camera check');
  await expect(camera).toContainText('open it again to retry');
  await expect(camera.getByRole('status').first()).toHaveText('Not available');
});

for (const width of [390, 1320])
  test.describe(`removing a key at ${width}px`, () => {
    test.use({ viewport: { width, height: 844 } });

    test('asks first, says what stops, and removes nothing until the answer', async ({
      page,
    }) => {
      await standIn(page, '/?live&keys=set');
      await openSection(page, 'Providers & keys');
      for (const [name, stops] of [
        [
          'Deepgram',
          'Until you add a key, no live session or dictation can start with Deepgram.',
        ],
        [
          'Anthropic',
          'Until you add a key, Anthropic can’t be used for cues, the live list, Ask or meeting notes, and no live session can start with it.',
        ],
      ]) {
        const row = page.getByRole('form', { name, exact: true });
        await row
          .getByRole('button', { name: `Configure ${name} key` })
          .click();
        const ask = row.getByRole('button', {
          name: 'Remove key…',
          exact: true,
        });
        const question = row.getByRole('group', {
          name: `Confirm removing the ${name} key`,
        });
        const before = await below(row, ask);
        await ask.click();
        await expect(question).toContainText(
          `Remove your ${name} key from the Keychain?`,
        );
        await expect(question).toContainText(stops);
        await expect(question).toContainText(
          `TalkQTE can’t show this key again, and it is not revoked at ${name}.`,
        );
        // Where the button was, not somewhere further down.
        expect(Math.abs((await below(row, question)) - before)).toBeLessThan(
          120,
        );
        await noOverflow(page);

        await question.getByRole('button', { name: 'Keep key' }).click();
        await expect(question).toHaveCount(0);
        await expect(ask).toBeFocused();
        await expect(row).toContainText('Saved ·');

        // A question left open is not there when the row is opened again.
        await page.waitForTimeout(650);
        await ask.click();
        await row.getByRole('button', { name: `Hide ${name} key` }).click();
        await row
          .getByRole('button', { name: `Configure ${name} key` })
          .click();
        await expect(ask).toBeVisible();
        await expect(question).toHaveCount(0);
      }
      expect(
        await page.evaluate(
          () =>
            window.providerKeysTest.calls.filter(
              ({ command }) => command === 'remove_provider_key',
            ).length,
        ),
      ).toBe(0);

      // A refused removal keeps the key and the question, on the safe answer.
      await refuse(page, ['remove_provider_key']);
      const row = page.getByRole('form', { name: 'Deepgram', exact: true });
      await page.waitForTimeout(650);
      await row.getByRole('button', { name: 'Remove key…' }).click();
      const remove = row.getByRole('button', {
        name: 'Remove key',
        exact: true,
      });
      await remove.focus();
      await page.keyboard.press('Enter');
      await expect(row.getByRole('alert')).toHaveText(REFUSED);
      await expect(row.getByRole('button', { name: 'Keep key' })).toBeFocused();
      await expect(row).toContainText('Saved ·');

      await refuse(page, []);
      await remove.click();
      await expect(row).toContainText('Not set');
      await expect(row.getByRole('status')).toHaveText(
        'Deepgram key removed from the Keychain.',
      );
    });
  });

const NOT_READ =
  'TalkQTE could not read this setting, so it may be on or off and can’t be changed just now. Leave Settings and open it again to retry.';

/** The commands are refused from before the page's first read. */
const refuseFromLaunch = (page: Page, commands: string[], reason = REFUSED) =>
  page.addInitScript(
    ([names, reason]) => {
      const refused = { names: [...names] };
      Object.assign(window, { refusedFromLaunch: refused });
      let internals: { invoke?: unknown } | undefined;
      // Wraps whatever the stand-in installs, whenever it does.
      Object.defineProperty(window, '__TAURI_INTERNALS__', {
        configurable: true,
        get: () => internals,
        set: (next: { invoke?: (...args: unknown[]) => Promise<unknown> }) => {
          let invoke = next.invoke;
          Object.defineProperty(next, 'invoke', {
            configurable: true,
            get: () =>
              invoke &&
              ((...args: unknown[]) =>
                refused.names.includes(args[0] as string)
                  ? Promise.reject(reason)
                  : invoke!(...args)),
            set: (value) => {
              invoke = value;
            },
          });
          internals = next;
        },
      });
    },
    [commands, reason] as const,
  );
const allowAgain = (page: Page) =>
  page.evaluate(() => {
    (
      window as unknown as { refusedFromLaunch: { names: string[] } }
    ).refusedFromLaunch.names = [];
  });

for (const width of [390, 1320])
  test.describe(`settings that could not be read at ${width}px`, () => {
    test.use({ viewport: { width, height: 844 } });

    test('reading the meeting window, and the menu bar and login, say so and come back', async ({
      page,
    }) => {
      await page.addInitScript(() => {
        Object.assign(window, {
          standInScreenReading: { on: true, access: 'granted' },
        });
      });
      await refuseFromLaunch(page, [
        'screen_reading_status',
        'presence_settings',
      ]);
      await standIn(page, '/?live&keys=set');
      await openSection(page, 'Capture & prompts');
      const reading = region(page, 'Read the meeting window');
      const presence = region(page, 'Menu bar and login');
      await expect(reading).toContainText(NOT_READ);
      await expect(presence).toContainText(
        'TalkQTE could not read these settings, so each may be on or off and can’t be changed just now. Leave Settings and open it again to retry.',
      );
      // Nothing that could be taken for what is saved.
      for (const part of [reading, presence])
        await expect(
          part.locator('input, button, [role="switch"]'),
        ).toHaveCount(0);
      await noOverflow(page);

      await allowAgain(page);
      await page.getByRole('button', { name: 'Notebook', exact: true }).click();
      await openSection(page, 'Capture & prompts');
      await expect(reading.getByRole('switch')).toBeChecked();
      await expect(
        presence.getByRole('checkbox', { name: 'Open at login' }),
      ).toBeEnabled();
      await expect(page.getByText('could not read')).toHaveCount(0);
    });

    test('the two Google Calendar switches say so and come back', async ({
      page,
    }) => {
      await page.route(/:\d+\/(\?.*)?$/, async (route) => {
        if (route.request().resourceType() !== 'document')
          return route.continue();
        const response = await route.fetch();
        await route.fulfill({
          response,
          body: (await response.text()).replace(
            '/src/main.tsx',
            '/tests/fixtures/native-direct-calendar.ts',
          ),
        });
      });
      const answers: Record<string, unknown> = {
        speaker_sides_from_attendees: true,
        suggest_calendar_series: false,
      };
      await page.goto('/?dcMode=connected&live&keys=set');
      await page.waitForFunction(() => !!window.directCalendarTest);
      await refuse(page, Object.keys(answers));
      await openSection(page, 'Capture & prompts');
      const calendars = region(page, 'Connected calendars');
      const names = [
        'Suggest speaker sides from attendees',
        'Suggest a series for repeating meetings',
      ];
      await expect(calendars.getByText(NOT_READ)).toHaveCount(2);
      for (const name of names) {
        await expect(calendars.getByText(name, { exact: true })).toBeVisible();
        await expect(calendars.getByRole('checkbox', { name })).toHaveCount(0);
      }
      await noOverflow(page);

      await refuse(page, []);
      await page.evaluate((answers) => {
        const app = window as unknown as {
          __TAURI_INTERNALS__: {
            invoke: (command: string, ...rest: unknown[]) => Promise<unknown>;
          };
        };
        const invoke = app.__TAURI_INTERNALS__.invoke;
        app.__TAURI_INTERNALS__.invoke = (command, ...rest) =>
          command in answers
            ? Promise.resolve(answers[command])
            : invoke(command, ...rest);
      }, answers);
      await page.getByRole('button', { name: 'Notebook', exact: true }).click();
      await openSection(page, 'Capture & prompts');
      await expect(
        calendars.getByRole('checkbox', { name: names[0] }),
      ).toBeChecked();
      await expect(
        calendars.getByRole('checkbox', { name: names[1] }),
      ).not.toBeChecked();
      await expect(calendars.getByText(NOT_READ)).toHaveCount(0);
    });
  });

for (const [where, path] of [
  ['in a lab run', '/?lab&keys=set'],
  ['on Windows', '/?live&keys=set&platform=windows'],
  ['on Linux', '/?live&keys=set&platform=linux'],
])
  test(`reading the meeting window stays absent ${where}, where it is not offered`, async ({
    page,
  }) => {
    await refuseFromLaunch(
      page,
      ['screen_reading_status'],
      'Lab runs do not read the screen.',
    );
    await standIn(page, path);
    await openSection(page, 'Capture & prompts');
    await expect(region(page, 'When a call starts')).toBeVisible();
    // Long enough for a late answer to have been drawn.
    await page.waitForTimeout(500);
    await expect(region(page, 'Read the meeting window')).toHaveCount(0);
  });

test('Open Login Items says when it did not open, and the message goes on the next try', async ({
  page,
}) => {
  await page.addInitScript(() => {
    Object.assign(window, {
      standInPresence: { openAtLogin: 'needsApproval' },
    });
  });
  await standIn(page, '/?live&keys=set');
  await openSection(page, 'Capture & prompts');
  const presence = region(page, 'Menu bar and login');
  const open = presence.getByRole('button', { name: 'Open Login Items' });
  await refuse(page, ['open_login_items']);
  await open.click();
  await expect(presence.getByRole('alert')).toHaveText(
    'Could not open System Settings.',
  );
  await refuse(page, []);
  await page.waitForTimeout(650);
  await open.click();
  await expect(presence.getByRole('alert')).toHaveCount(0);
});

const readyDetails = async (page: Page) => {
  const details = page.locator('.session-ready-details');
  await details.locator('summary').click();
  await expect(details).toContainText('Start begins capture');
  return details;
};

for (const width of [390, 1320])
  test.describe(`before a session at ${width}px`, () => {
    test.use({ viewport: { width, height: 844 } });

    test('Details says the meeting window may be read when its setting could not be', async ({
      page,
    }) => {
      // The session reads the setting for itself, so this page not knowing it
      // stops nothing.
      await page.addInitScript(() => {
        Object.assign(window, {
          standInScreenReading: { on: true, access: 'granted' },
        });
      });
      await refuseFromLaunch(page, ['screen_reading_status']);
      await standIn(page, '/?live&keys=set');
      const details = await readyDetails(page);
      await expect(details.getByText(/Google Meet or Zoom window/)).toHaveText(
        /^TalkQTE may also read the text in the Google Meet or Zoom window on this Mac: it could not read whether that is on\. No picture is kept or sent, and the text goes to .+ only with a question you send\.$/,
      );
      await noOverflow(page);
      await expect(
        page.getByRole('button', { name: 'Start live session', exact: true }),
      ).toBeEnabled();
      // Saying so turns nothing on and asks for nothing.
      expect(
        await page.evaluate(() =>
          window.screenReadingTest.calls.filter(
            ({ command }) => command !== 'screen_reading_status',
          ),
        ),
      ).toEqual([]);

      // Read after all: the plain sentence is back.
      await allowAgain(page);
      await openSection(page, 'Capture & prompts');
      await expect(
        region(page, 'Read the meeting window').getByRole('switch'),
      ).toBeChecked();
      await page.getByRole('button', { name: 'Notebook', exact: true }).click();
      await expect(
        (await readyDetails(page)).getByText(/Google Meet or Zoom window/),
      ).toHaveText(/^TalkQTE also reads the text/);
    });
  });

for (const platform of ['windows', 'linux'])
  test(`Details says nothing of the meeting window on ${platform}, which has no reader`, async ({
    page,
  }) => {
    await refuseFromLaunch(page, ['screen_reading_status']);
    await standIn(page, `/?live&keys=set&platform=${platform}`);
    const details = await readyDetails(page);
    await page.waitForTimeout(500);
    await expect(details).not.toContainText('Google Meet or Zoom window');
  });
