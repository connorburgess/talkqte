import AxeBuilder from '@axe-core/playwright';
import { expect, test, type Page } from '@playwright/test';
import type {} from './fixtures/native-microphone';
import type {} from './fixtures/native-meeting-history';

// A saved meeting that says its audio was recorded but not saved. Fictional
// meetings only; the player's parts are declared, never played.

const meeting = {
  title: 'Fictional allotment sync',
  startedAtMs: Date.UTC(2026, 10, 30, 9),
  durationMs: 900_000,
  sources: 'both',
  transcript: [
    { atMs: 2_000, label: 'you', text: 'The fictional rota has two gaps.' },
    { atMs: 722_000, label: 'them', text: 'Back after the break.' },
  ],
  notes: '',
  cues: [],
};
const resumed = {
  ...meeting,
  gaps: [{ atMs: 600_000, untilMs: 720_000 }],
};
const part = (offsetMs: number) => ({
  part: 0,
  offsetMs,
  tracks: [{ track: 'microphone', durationMs: 180_000 }],
});

async function load(page: Page, path = '/') {
  await page.route('**/*', async (route) => {
    if (route.request().resourceType() !== 'document') return route.continue();
    const response = await route.fetch();
    await route.fulfill({
      response,
      body: (await response.text()).replace(
        '/src/main.tsx',
        '/tests/fixtures/native-microphone.ts',
      ),
    });
  });
  await page.goto(path);
}

async function open(
  page: Page,
  item: typeof meeting,
  audio: ReturnType<typeof part>[],
  missing: number[],
  waiting: number[] = [],
) {
  await page.addInitScript(
    ([item, audio, missing, waiting]) => {
      Object.assign(window, {
        standInMeetings: [item],
        standInAudio: { [item.title]: audio },
        standInMissingAudio: { [item.title]: missing },
        standInWaitingAudio: { [item.title]: waiting },
      });
    },
    [item, audio, missing, waiting] as const,
  );
  await load(page);
  await page.getByRole('button', { name: 'Meetings', exact: true }).click();
  await row(page).click();
  await expect(
    page.getByRole('button', { name: 'Back to meetings', exact: true }),
  ).toBeFocused();
}

const row = (page: Page) =>
  page
    .getByRole('list', { name: 'Meetings' })
    .getByRole('button', { name: new RegExp('^' + meeting.title) });
const notice = (page: Page) => page.getByText(/recording.* saved\.|audio wasn/);

test('a reopened meeting still says its audio was not saved', async ({
  page,
}) => {
  await open(page, meeting, [], [0]);
  const audio = page.getByRole('region', { name: 'Audio', exact: true });
  await expect(audio).toContainText('This meeting’s audio wasn’t saved.');
  await expect(audio.getByRole('button')).toHaveCount(0);
  // Quiet: part of the page, not an announcement.
  await expect(audio.getByRole('alert')).toHaveCount(0);

  await page.getByRole('button', { name: 'Back to meetings' }).click();
  await row(page).click();
  await expect(notice(page)).toHaveCount(1);
});

test('a resumed meeting names the lost part and still plays the earlier one', async ({
  page,
}) => {
  await open(page, resumed, [part(0)], [720_000]);
  await expect(notice(page)).toHaveText(
    'The recording that started at 12:00 wasn’t saved.',
  );
  const player = page.getByRole('region', { name: 'Audio', exact: true });
  await expect(player).toHaveCount(1);
  await expect(player.getByRole('button', { name: 'Play' })).toBeEnabled();
});

test('a later part that was saved does not hide the earlier loss', async ({
  page,
}) => {
  await open(page, resumed, [part(720_000)], [0]);
  await expect(notice(page)).toHaveText(
    'The recording that started at 0:00 wasn’t saved.',
  );
});

test('several lost parts are named together', async ({ page }) => {
  await open(page, resumed, [], [0, 720_000]);
  await expect(notice(page)).toHaveText(
    'The recordings that started at 0:00 and 12:00 weren’t saved.',
  );
});

const again = 'TalkQTE will try again when you reopen this meeting.';

test('audio that still waits is never called lost or saved', async ({
  page,
}) => {
  await open(page, meeting, [], [], [0]);
  const audio = page.getByRole('region', { name: 'Audio', exact: true });
  await expect(audio).toContainText(
    `This meeting’s audio isn’t in place yet. ${again}`,
  );
  await expect(notice(page)).toHaveCount(0);
  await expect(audio.getByRole('button')).toHaveCount(0);
});

test('a resumed meeting tells waiting parts from lost ones', async ({
  page,
}) => {
  await open(page, resumed, [part(0)], [300_000], [720_000, 840_000]);
  await expect(notice(page)).toHaveText(
    'The recording that started at 5:00 wasn’t saved.',
  );
  await expect(
    page.getByText(
      `The recordings that started at 12:00 and 14:00 aren’t in place yet. ${again}`,
    ),
  ).toBeVisible();
  const player = page.getByRole('region', { name: 'Audio', exact: true });
  await expect(player.getByRole('button', { name: 'Play' })).toBeEnabled();
});

test('recording off and complete audio make no claim', async ({ page }) => {
  await open(page, resumed, [], []);
  await expect(page.getByText('Back after the break.')).toBeVisible();
  await expect(notice(page)).toHaveCount(0);
  await expect(
    page.getByRole('region', { name: 'Audio', exact: true }),
  ).toHaveCount(0);
});

test('the notice from a session that just ended is there on opening the meeting', async ({
  page,
}) => {
  await load(page, '/?live&processor=1&audio-attach-failed');
  await page.evaluate(async () => {
    await window.liveTest.publish({
      live: true,
      status: 'running',
      transcript: [],
      notes: '',
      cue: null,
      sources: { microphone: true },
    });
    await window.liveTest.publish({
      status: 'ended',
      elapsedMs: 900_000,
      transcript: [
        {
          id: 'fictional-1',
          atMs: 1_000,
          speaker: 'You',
          text: 'The spare key is by the gate.',
        },
      ],
    });
  });
  await page.getByRole('button', { name: 'Open in Meetings' }).click();
  await expect(
    page.getByRole('region', { name: 'Audio', exact: true }),
  ).toContainText('This meeting’s audio wasn’t saved.');
});

for (const width of [390, 1440]) {
  test(`the notice fits and is accessible at ${width}px`, async ({
    page,
  }, info) => {
    await page.setViewportSize({ width, height: 900 });
    await open(page, resumed, [part(0)], [720_000], [840_000]);
    const waits = page.getByText(again);
    await waits.scrollIntoViewIfNeeded();
    await expect(notice(page)).toBeInViewport({ ratio: 1 });
    await expect(waits).toBeInViewport({ ratio: 1 });
    expect(
      await page.evaluate(
        () =>
          document.documentElement.scrollWidth <=
          document.documentElement.clientWidth,
      ),
    ).toBe(true);
    const { violations } = await new AxeBuilder({ page })
      .include('.history')
      .analyze();
    expect(violations).toEqual([]);
    await page.screenshot({ path: info.outputPath(`notice-${width}.png`) });
  });
}
