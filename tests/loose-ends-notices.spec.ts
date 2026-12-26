// What leaves the private Loose ends checklist, what stays and what is said.
// Fictional meetings only; no capture, provider or network request.
import { expect, test, type Page } from '@playwright/test';
import type { KeptMeeting } from '../src/lib/meetingHistory';
import { standIn, startLive } from './fixtures/stand-in';
import type {} from './fixtures/native-meeting-history';

const SIGNAGE = 'Will the pier signage ship before Friday?';
const KEYS = 'Who confirms the loading-bay key handoff?';
const CONES = 'Do we need extra cones for the ferry lane?';
const LIGHTING = 'Is the south lighting inspection booked?';
const MAP = 'Send the revised dock map.';

const notes = (questions: string[], action?: string) =>
  [
    '## Open questions',
    ...questions.map((text) => `- ${text}`),
    ...(action ? ['', '## Action items', `- ${action}`] : []),
  ].join('\n');
const NORTH_2 = notes([SIGNAGE, KEYS], MAP);

const meeting = (
  id: string,
  title: string,
  startedAtMs: number,
  meetingNotes: string,
): Omit<KeptMeeting, 'revision'> => ({
  id: id.repeat(32),
  title,
  startedAtMs,
  durationMs: 1_800_000,
  sources: 'microphone',
  notes: '',
  meetingNotes,
  notesRevision: 1,
  cues: [],
  transcript: [
    { atMs: 4_000, text: 'Shall we begin with the pier?' },
    { atMs: 9_000, text: 'I will send the revised dock map.' },
  ],
});

const MEETINGS = [
  {
    ...meeting('a', 'Harbor sync North W2', 1_750_300_000_000, NORTH_2),
    commitments: [
      {
        actionId: 'a1',
        notesRevision: 1,
        sources: [
          {
            kind: 'note' as const,
            lineNumber: 6,
            sectionHeading: 'Action items',
            lineText: `- ${MAP}`,
          },
          {
            kind: 'transcript' as const,
            lineIndex: 1,
            atMs: 9_000,
            text: 'I will send the revised dock map.',
          },
        ],
        quotedText: MAP,
        status: 'open' as const,
        confirmedAtMs: 1_750_400_000_000,
        updatedAtMs: 1_750_400_000_000,
      },
    ],
  },
  meeting('b', 'Harbor sync North W1', 1_750_200_000_000, notes([CONES])),
  meeting('c', 'Harbor sync South W2', 1_750_100_000_000, notes([LIGHTING])),
  meeting('d', 'Harbor sync South W1', 1_750_000_000_000, notes([])),
  meeting('e', 'Harbor sync spare', 1_749_000_000_000, notes([])),
];

const panel = (page: Page) => page.getByRole('region', { name: 'Loose ends' });
const rows = (page: Page) => panel(page).locator('.loose-ends-item');
const alert = (page: Page) => panel(page).getByRole('alert');
const row = (page: Page, text: string) =>
  panel(page).getByRole('checkbox', { name: text });

/** Runs a command as the app would, from outside the page on show. */
const run = (page: Page, command: string, args: unknown) =>
  page.evaluate(
    ([name, input]) =>
      (
        window as unknown as {
          __TAURI_INTERNALS__: {
            invoke: (name: string, args: unknown) => Promise<unknown>;
          };
        }
      ).__TAURI_INTERNALS__.invoke(name, input),
    [command, args] as const,
  );

const revision = (page: Page, letter: string) =>
  page.evaluate(
    (id) => window.historyTest.meetings().find((m) => m.id === id)!.revision,
    letter.repeat(32),
  );

/** Rust does not announce a notes edit. */
const editNotes = async (page: Page, letter: string, edit: string) =>
  run(page, 'edit_kept_meeting_notes', {
    id: letter.repeat(32),
    revision: await revision(page, letter),
    edit,
  });

const seriesId = (page: Page, side: string) =>
  page.evaluate(
    (name) => window.historyTest.series().find((s) => s.name === name)!.id,
    side,
  );

const meetingsPage = (page: Page) =>
  page.getByRole('button', { name: 'Meetings', exact: true }).click();
const notebook = (page: Page) =>
  page.getByRole('button', { name: 'Notebook', exact: true }).click();

async function openSeries(page: Page, side: string) {
  await meetingsPage(page);
  await page
    .getByRole('button', { name: new RegExp(`^Harbor sync ${side} W2`) })
    .click();
  await page.getByRole('button', { name: `Since last time: ${side}` }).click();
}

async function open(page: Page) {
  await page.addInitScript((saved) => {
    (window as typeof window & { standInMeetings?: unknown }).standInMeetings =
      saved;
  }, MEETINGS);
  await standIn(page);
  for (const [name, letters] of [
    ['North', 'ab'],
    ['South', 'cd'],
  ])
    await run(page, 'create_meeting_series', {
      name,
      members: [...letters].map((letter) => ({
        id: letter.repeat(32),
        revision: 1,
      })),
    });
}

/** The box of an open question on its series page, live or not. */
const bring = (page: Page, text: string) =>
  page
    .getByRole('checkbox', { name: `Bring to next call: ${text}` })
    .or(page.getByRole('checkbox', { name: `Bring to this call: ${text}` }));

async function pick(page: Page, side: string, ...texts: string[]) {
  await openSeries(page, side);
  // The box changes when the choice has been stored and the page read again.
  for (const text of texts) {
    await bring(page, text).click();
    await expect(bring(page, text)).toBeChecked();
  }
}

/** Both of North's latest questions and South's, on the checklist. */
async function pickBoth(page: Page) {
  await open(page);
  await startLive(page);
  await pick(page, 'North', SIGNAGE, KEYS);
  await notebook(page);
  await pick(page, 'South', LIGHTING);
  await notebook(page);
  await expect(rows(page)).toHaveCount(3);
}

async function commitments(page: Page) {
  await meetingsPage(page);
  await page.getByRole('tab', { name: /Commitments/ }).click();
}

test('closing a commitment leaves its meeting’s open questions and their ticks alone', async ({
  page,
}) => {
  await pickBoth(page);
  await row(page, SIGNAGE).check();
  await commitments(page);
  await page
    .locator('.commitment-card')
    .getByRole('button', { name: 'Close' })
    .click();
  await expect(page.locator('.commitment-card')).toHaveCount(0);
  await notebook(page);

  await expect(panel(page)).toContainText('1/3 covered');
  await expect(row(page, SIGNAGE)).toBeChecked();
  await expect(row(page, KEYS)).not.toBeChecked();
  await expect(alert(page)).toHaveCount(0);

  // The series shows them as chosen, and unticking still removes one.
  await openSeries(page, 'North');
  const chosen = bring(page, KEYS);
  await expect(chosen).toBeChecked();
  await chosen.click();
  await expect(chosen).not.toBeChecked();
  await notebook(page);
  await expect(rows(page)).toHaveCount(2);
});

test('a renamed meeting keeps its questions and shows the new title', async ({
  page,
}) => {
  await pickBoth(page);
  await run(page, 'rename_kept_meeting', {
    id: 'a'.repeat(32),
    title: 'Renamed pier review',
  });
  await meetingsPage(page);
  await notebook(page);
  await expect(rows(page)).toHaveCount(3);
  await expect(rows(page).filter({ hasText: SIGNAGE })).toContainText(
    'Renamed pier review',
  );
  await expect(alert(page)).toHaveCount(0);
});

test('edited notes take that meeting’s questions with a word about it, and only that meeting’s', async ({
  page,
}) => {
  await pickBoth(page);
  await meetingsPage(page);
  // A choice names the revision of its meeting's notes, so an edit of one
  // line takes the other question of that meeting too.
  await editNotes(page, 'a', notes(['Will the signage ship at all?', KEYS]));
  await notebook(page);
  await expect(alert(page)).toContainText(
    '2 open questions left this list. Their notes changed.',
  );
  await expect(rows(page)).toHaveCount(1);
  await expect(row(page, LIGHTING)).toBeVisible();
  await expect(alert(page)).not.toContainText(/pier|signage|Harbor|North/);
});

test('a question edited before the call is never shown when the session starts', async ({
  page,
}) => {
  await open(page);
  await pick(page, 'North', SIGNAGE);
  await notebook(page);
  await expect(row(page, SIGNAGE)).toBeVisible();
  await editNotes(page, 'a', notes(['Something else entirely?']));
  await page.evaluate(() => window.historyTest.holdNextCalls());
  await startLive(page);
  await page.waitForFunction(() => window.historyTest.nextCallHeld());
  await expect(panel(page)).toContainText('Checking…');
  await expect(panel(page).getByText(SIGNAGE)).toBeHidden();
  await page.evaluate(() => window.historyTest.releaseNextCall());
  await expect(alert(page)).toContainText('Its notes changed.');
  await expect(rows(page)).toHaveCount(0);
});

test('unlinking takes only that series’ questions', async ({ page }) => {
  await pickBoth(page);
  await run(page, 'unlink_meeting_from_series', {
    seriesId: await seriesId(page, 'South'),
    meetingId: 'd'.repeat(32),
  });
  // South fell below two meetings, so its choice went with it.
  await meetingsPage(page);
  await notebook(page);
  await expect(alert(page)).toContainText(
    'An open question left this list. Its meeting was deleted or its series changed.',
  );
  await expect(rows(page)).toHaveCount(2);

  await openSeries(page, 'North');
  await page
    .getByRole('button', { name: 'Unlink Harbor sync North W1' })
    .click();
  await expect(
    page.getByRole('heading', { level: 1, name: 'Meetings' }),
  ).toBeVisible();
  await notebook(page);
  await expect(alert(page)).toContainText(
    '2 open questions left this list. Their meeting was deleted or their series changed.',
  );
  await expect(rows(page)).toHaveCount(0);
});

test('linking another meeting takes nothing, and neither does unlinking it', async ({
  page,
}) => {
  await pickBoth(page);
  const id = await seriesId(page, 'North');
  await run(page, 'add_meetings_to_series', {
    seriesId: id,
    members: [{ id: 'e'.repeat(32), revision: 1 }],
  });
  await meetingsPage(page);
  await notebook(page);
  await expect(panel(page)).toContainText('0/3 covered');
  await expect(alert(page)).toHaveCount(0);

  await run(page, 'unlink_meeting_from_series', {
    seriesId: id,
    meetingId: 'e'.repeat(32),
  });
  await meetingsPage(page);
  await notebook(page);
  // A choice goes with its own meeting only.
  await expect(panel(page)).toContainText('0/3 covered');
  await expect(alert(page)).toHaveCount(0);
});

test('deleting a meeting takes only its own series’ questions', async ({
  page,
}) => {
  await pickBoth(page);
  await page.evaluate(
    (id) => window.historyTest.deleteExternal(id),
    'b'.repeat(32),
  );
  await expect(alert(page)).toContainText(
    '2 open questions left this list. Their meeting was deleted or their series changed.',
  );
  await expect(rows(page)).toHaveCount(1);
  await expect(row(page, LIGHTING)).toBeVisible();

  // That unrelated deletion does not cost South its question later either.
  await run(page, 'rename_kept_meeting', {
    id: 'c'.repeat(32),
    title: 'Renamed lighting review',
  });
  await meetingsPage(page);
  await notebook(page);
  await expect(rows(page)).toContainText('Renamed lighting review');
});

test('deleting from Meetings, before a session, also spares the other series', async ({
  page,
}) => {
  await open(page);
  await pick(page, 'North', SIGNAGE);
  await notebook(page);
  await pick(page, 'South', LIGHTING);
  await meetingsPage(page);
  await page.getByRole('button', { name: 'Back to meetings' }).click();
  await page.getByRole('button', { name: /^Harbor sync North W1/ }).click();
  await page.getByRole('button', { name: 'Delete meeting…' }).click();
  await page
    .getByRole('button', { name: 'Delete meeting', exact: true })
    .click();
  await expect(
    page.getByRole('button', { name: /^Harbor sync North W1/ }),
  ).toHaveCount(0);
  await notebook(page);
  await expect(alert(page)).toContainText(
    'An open question left this list. Its meeting was deleted or its series changed.',
  );
  await expect(rows(page)).toHaveCount(1);
  await expect(row(page, LIGHTING)).toBeVisible();
});

test('saved history that cannot be read shows no row and says so', async ({
  page,
}) => {
  await pickBoth(page);
  await page.evaluate(() => window.historyTest.setAvailability('unavailable'));
  await meetingsPage(page);
  await notebook(page);
  await expect(alert(page)).toContainText(
    'Loose ends couldn’t be read, so none are shown.',
  );
  await expect(rows(page)).toHaveCount(0);
});

test('a question and a commitment that leave together are both named', async ({
  page,
}) => {
  await open(page);
  await pick(page, 'North', SIGNAGE);
  await notebook(page);
  await commitments(page);
  const box = page.getByRole('checkbox', { name: 'Bring to next call' });
  await box.click();
  await expect(box).toBeChecked();
  await editNotes(page, 'a', notes([KEYS]));
  await notebook(page);
  await expect(alert(page)).toContainText(
    'An open question left this list. Its notes changed.',
  );
  await expect(alert(page)).toContainText(
    'A commitment left this list. Its notes changed, so it needs confirming again.',
  );
  await panel(page).getByRole('button', { name: 'Dismiss' }).click();
  await expect(panel(page)).toHaveCount(0);
});

test('a commitment’s transcript line is refused when its meeting changed, then opens from the fresh list', async ({
  page,
}) => {
  await open(page);
  await commitments(page);
  const jump = page
    .locator('.commitment-card')
    .getByRole('button', { name: /^Transcript/ });
  await expect(jump).toBeVisible();
  // Changed where the page is not told.
  await run(page, 'rename_kept_meeting', {
    id: 'a'.repeat(32),
    title: 'Renamed pier review',
  });
  await jump.click();
  await expect(page.getByRole('alert')).toHaveText(
    '“Renamed pier review” changed after this list was read, so it was not opened. Check the list and choose again.',
  );
  await expect(page.locator('.transcript-line')).toHaveCount(0);
  await expect(page.locator('.commitment-card')).toContainText(
    'Renamed pier review',
  );

  await jump.click();
  await expect(
    page.locator('.transcript-line', { hasText: 'revised dock map' }),
  ).toBeFocused();
  await expect(page.getByRole('alert')).toHaveCount(0);
});

test('a refused commitment that no longer stands leaves the list, with focus kept on the page', async ({
  page,
}) => {
  await open(page);
  await commitments(page);
  const jump = page
    .locator('.commitment-card')
    .getByRole('button', { name: /^Transcript/ });
  await jump.focus();
  await editNotes(page, 'a', notes([KEYS]));
  await page.keyboard.press('Enter');
  await expect(page.getByRole('alert')).toContainText('was not opened');
  await expect(page.locator('.commitment-card')).toHaveCount(0);
  await expect(
    page.getByRole('button', { name: 'Open', exact: true }),
  ).toBeFocused();
});
