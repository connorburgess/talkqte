import AxeBuilder from '@axe-core/playwright';
import { test, expect, type Page } from '@playwright/test';
import { overflowWhenResized } from './fixtures/painted-overflow';
import { standIn, startLive } from './fixtures/stand-in';
import type {} from './fixtures/native-meeting-history';

const NORTH_WEEK_2_NOTES = [
  '## Decisions',
  '- Keep north pier closed until Tuesday (0:09).',
  '',
  '## Open questions',
  '- Will the pier signage ship before Friday?',
  '- Who confirms the loading-bay key handoff?',
  '',
  '## Action items',
  '- Morgan to send the revised dock map.',
].join('\n');

const NORTH_WEEK_1_NOTES = [
  '## Decisions',
  '- Use the temporary north gate for deliveries.',
  '',
  '## Open questions',
  '- Do we need extra cones for the ferry lane?',
].join('\n');

const SOUTH_WEEK_2_NOTES = [
  '## Decisions',
  '- Open south promenade on Wednesday.',
  '',
  '## Open questions',
  '- Is the south lighting inspection booked?',
].join('\n');

const SOUTH_WEEK_1_UNSTRUCTURED_NOTES =
  'General recap without headings. Everything moved to next week.';

async function seedTwoSimilarSeriesFixtures(page: Page) {
  await standIn(page);
  await page.evaluate(
    ({ north2, north1, south2, south1 }) => {
      window.historyTest.add({
        title: 'Harbor rollout sync · North W2',
        startedAtMs: 1_750_200_000_000,
        durationMs: 1_800_000,
        sources: 'microphone',
        notes: 'Private personal scratchpad.',
        meetingNotes: north2,
        cues: [],
        transcript: [
          { atMs: 9_000, text: 'Keep the north pier closed until Tuesday.' },
        ],
      });
      window.historyTest.add({
        title: 'Harbor rollout sync · North W1',
        startedAtMs: 1_749_600_000_000,
        durationMs: 1_500_000,
        sources: 'microphone',
        notes: 'Older notes.',
        meetingNotes: north1,
        archived: true,
        cues: [],
        transcript: [{ atMs: 5_000, text: 'Use the temporary north gate.' }],
      });
      window.historyTest.add({
        title: 'Harbor rollout sync · South W2',
        startedAtMs: 1_750_100_000_000,
        durationMs: 1_200_000,
        sources: 'microphone',
        notes: 'South notes.',
        meetingNotes: south2,
        cues: [],
        transcript: [{ atMs: 3_000, text: 'Open south promenade.' }],
      });
      window.historyTest.add({
        title: 'Harbor rollout sync · South W1',
        startedAtMs: 1_749_500_000_000,
        durationMs: 900_000,
        sources: 'microphone',
        notes: 'South older notes.',
        meetingNotes: south1,
        cues: [],
        transcript: [{ atMs: 2_000, text: 'General recap.' }],
      });
    },
    {
      north2: NORTH_WEEK_2_NOTES,
      north1: NORTH_WEEK_1_NOTES,
      south2: SOUTH_WEEK_2_NOTES,
      south1: SOUTH_WEEK_1_UNSTRUCTURED_NOTES,
    },
  );
  await page.getByRole('button', { name: 'Meetings', exact: true }).click();
}

test('two similarly titled series stay separate, newest-first, with saved note-line jump and Open notes fallback', async ({
  page,
}) => {
  await seedTwoSimilarSeriesFixtures(page);

  // Open North W2 and link with archived North W1 manually.
  await page
    .getByRole('button', { name: /^Harbor rollout sync · North W2/ })
    .click();
  await page
    .getByRole('button', { name: 'Link meetings', exact: true })
    .click();

  const dialog = page.getByRole('dialog', { name: 'Link meetings' });
  await expect(dialog).toBeVisible();

  // Never auto-suggests or pre-selects any other meeting.
  const checkboxes = dialog.locator('input[type="checkbox"]');
  const count = await checkboxes.count();
  expect(count).toBeGreaterThanOrEqual(3);
  for (let i = 0; i < count; i++) {
    await expect(checkboxes.nth(i)).not.toBeChecked();
  }

  // Archived record is clearly labelled.
  const northW1Option = dialog.locator('label.series-picker-option-label', {
    hasText: 'Harbor rollout sync · North W1',
  });
  await expect(northW1Option.getByText('Archived')).toBeVisible();

  await dialog.getByLabel('Series name').fill('Harbor rollout (North)');
  await northW1Option.locator('input[type="checkbox"]').check();

  // Inspection section shows both records before Save links.
  await expect(
    dialog.getByRole('heading', { name: 'Meetings in this series (2)' }),
  ).toBeVisible();
  await dialog.getByRole('button', { name: 'Save links', exact: true }).click();

  // Opens Since last time immediately, newest start first.
  await expect(
    page.getByRole('heading', { level: 1, name: 'Harbor rollout (North)' }),
  ).toBeVisible();
  const northHeadings = page.locator('.series-meeting-card h2');
  await expect(northHeadings).toHaveText([
    'Harbor rollout sync · North W2',
    'Harbor rollout sync · North W1',
  ]);

  // Open questions are labelled "Open at this meeting".
  await expect(
    page
      .getByRole('heading', { level: 3, name: 'Open at this meeting' })
      .first(),
  ).toBeVisible();

  // Typed timestamp "(0:09)" in Decisions stays plain text, never a transcript link.
  const decisionRow = page.locator('.series-item-row', {
    hasText: 'Keep north pier closed until Tuesday (0:09).',
  });
  await expect(decisionRow.locator('.notes-cite')).toHaveCount(0);

  // Saved note-line citation button jumps to the exact saved note line.
  await page
    .getByRole('button', {
      name: 'Open saved note line 5 in Harbor rollout sync · North W2',
    })
    .click();
  const highlightedLine = page.locator(
    '.saved-meeting-notes [data-note-line="5"].is-cited-note-line',
  );
  await expect(highlightedLine).toBeVisible();
  await expect(highlightedLine).toContainText(
    'Will the pier signage ship before Friday?',
  );
  await expect(highlightedLine).toBeFocused();

  // Return to Meetings and create the second similarly titled series (South)
  // including a record without recognized sections (Open notes fallback).
  await page
    .getByRole('button', { name: 'Back to meetings', exact: true })
    .click();
  await page
    .getByRole('button', { name: /^Harbor rollout sync · South W2/ })
    .click();
  await page
    .getByRole('button', { name: 'Link meetings', exact: true })
    .click();
  const southDialog = page.getByRole('dialog', { name: 'Link meetings' });
  await southDialog.getByLabel('Series name').fill('Harbor rollout (South)');
  await southDialog
    .locator('label.series-picker-option-label', {
      hasText: 'Harbor rollout sync · South W1',
    })
    .locator('input[type="checkbox"]')
    .check();
  await southDialog
    .getByRole('button', { name: 'Save links', exact: true })
    .click();

  await expect(
    page.getByRole('heading', { level: 1, name: 'Harbor rollout (South)' }),
  ).toBeVisible();
  // Zero cross-series leakage from North.
  await expect(page.locator('.series-view')).not.toContainText(
    'Harbor rollout sync · North',
  );
  // South W1 lacks recognized sections and offers Open notes fallback.
  const southW1Card = page.locator('.series-meeting-card', {
    hasText: 'Harbor rollout sync · South W1',
  });
  await expect(
    southW1Card.getByText(
      'No recognized Decisions, Open questions, or Action items sections were found in the kept notes. Open notes to review it.',
    ),
  ).toBeVisible();
  await southW1Card
    .locator('.series-fallback')
    .getByRole('button', { name: 'Open notes', exact: true })
    .click();
  await expect(
    page.getByRole('heading', {
      level: 1,
      name: 'Harbor rollout sync · South W1',
    }),
  ).toBeVisible();
});

async function linkSeries(page: Page, side: 'North' | 'South') {
  await page
    .getByRole('button', {
      name: new RegExp(`^Harbor rollout sync · ${side} W2`),
    })
    .click();
  await page
    .getByRole('button', { name: 'Link meetings', exact: true })
    .click();
  const dialog = page.getByRole('dialog', { name: 'Link meetings' });
  await dialog.getByLabel('Series name').fill(`Harbor rollout (${side})`);
  await dialog
    .locator('label.series-picker-option-label', {
      hasText: `Harbor rollout sync · ${side} W1`,
    })
    .locator('input[type="checkbox"]')
    .check();
  await dialog.getByRole('button', { name: 'Save links', exact: true }).click();
}

async function pickNorthQuestions(page: Page) {
  await seedTwoSimilarSeriesFixtures(page);
  await linkSeries(page, 'North');
  // Pick two open questions into the session-only checklist.
  await page
    .getByRole('checkbox', {
      name: 'Bring to next call: Will the pier signage ship before Friday?',
    })
    .check();
  await page
    .getByRole('checkbox', {
      name: 'Bring to next call: Who confirms the loading-bay key handoff?',
    })
    .check();

  await page
    .getByRole('button', { name: 'Open Loose ends in notebook (2)' })
    .click();
}

async function delayNorthFailure(page: Page) {
  await pickNorthQuestions(page);
  await page.evaluate(async () => {
    const history = window.historyTest;
    const source = history
      .meetings()
      .find((m) => m.title.endsWith('North W1'))!;
    history.holdNextCall();
    await history.deleteExternal(source.id);
  });
  await page.waitForFunction(() => window.historyTest.nextCallHeld());
}

test('delayed verification of removed North questions leaves a new South selection intact', async ({
  page,
}) => {
  await delayNorthFailure(page);
  const panel = page.getByRole('region', { name: 'Loose ends' });
  await panel.getByRole('button', { name: /Remove loose end: Will/ }).click();
  // That write is read back, and the read finds the other row gone with its
  // deleted meeting: it leaves with its line, which is dismissed.
  await expect(panel.getByRole('alert')).toContainText(
    'An open question left this list. Its meeting was deleted or its series changed.',
  );
  await expect(panel.locator('.loose-ends-item')).toHaveCount(0);
  await panel.getByRole('button', { name: 'Dismiss' }).click();
  await page.getByRole('button', { name: 'Meetings', exact: true }).click();
  await linkSeries(page, 'South');
  await page
    .getByRole('checkbox', {
      name: /Bring to next call: Is the south lighting/,
    })
    .check();
  await page
    .getByRole('button', { name: 'Open Loose ends in notebook (1)' })
    .click();
  const south = panel.getByRole('checkbox', { name: /south lighting/ });
  await expect(south).toBeVisible();
  await page.evaluate(async () => {
    window.historyTest.releaseNextCall();
    // Give the late answer and React's resulting render time to settle.
    await new Promise<void>((resolve) =>
      requestAnimationFrame(() => requestAnimationFrame(() => resolve())),
    );
  });
  await expect(south).toBeVisible();
  await expect(panel.getByRole('alert')).toHaveCount(0);
  await expect(panel.locator('.loose-ends-item')).toHaveCount(1);
});

test('delayed verification still clears all North questions after a manual tick', async ({
  page,
}) => {
  await delayNorthFailure(page);
  const panel = page.getByRole('region', { name: 'Loose ends' });
  await panel.getByRole('checkbox', { name: /pier signage/ }).check();
  await expect(panel).toContainText('1/2 covered');
  await page.evaluate(() => window.historyTest.releaseNextCall());
  await expect(panel.getByRole('alert')).toContainText(
    '2 open questions left this list. Their meeting was deleted or their series changed.',
  );
  await expect(panel.locator('.loose-ends-item')).toHaveCount(0);
  await expect(panel).not.toContainText('North');
});

test('picking two open questions into live session Loose ends checklist: manual tick only, unaffected by speech/cues, zero export/provider leakage, clears on stop', async ({
  page,
}) => {
  await pickNorthQuestions(page);
  const panel = page.getByRole('region', { name: 'Loose ends' });
  await expect(panel).toBeVisible();
  await expect(panel).toContainText('0/2 covered');

  // Start a live session and verify the checklist stays attached to this session.
  await startLive(page);
  await expect(panel).toContainText('Private · this live session');

  // Tick one manually; the other stays unchecked.
  const firstCheck = panel.getByRole('checkbox', {
    name: /Will the pier signage ship before Friday\?/,
  });
  const secondCheck = panel.getByRole('checkbox', {
    name: /Who confirms the loading-bay key handoff\?/,
  });
  await firstCheck.check();
  await expect(firstCheck).toBeChecked();
  await expect(secondCheck).not.toBeChecked();
  await expect(panel).toContainText('1/2 covered');

  // Arriving transcript speech and a cue never tick or untick either checkbox.
  await page.evaluate(async () => {
    await window.liveTest.say(
      'Yes, the pier signage ships Thursday and Sam owns the loading-bay key handoff.',
      'Confirm the loading-bay key handoff with Sam?',
    );
  });
  await expect(firstCheck).toBeChecked();
  await expect(secondCheck).not.toBeChecked();

  // Historical meeting was never modified by ticking the session checklist.
  const northW2 = await page.evaluate(() =>
    window.historyTest
      .meetings()
      .find((m) => m.title === 'Harbor rollout sync · North W2'),
  );
  expect(northW2?.revision).toBe(1);
  expect(northW2?.meetingNotesEdit).toBeUndefined();

  // Zero checklist leakage into notes, focus, prior context, or provider commands.
  const leakedCall = await page.evaluate(() =>
    window.microphoneTest.calls.some(
      (cmd) =>
        cmd === 'set_notes' ||
        cmd === 'set_focus' ||
        cmd === 'set_prior_notes' ||
        cmd === 'send_meeting_question' ||
        cmd.includes('checklist'),
    ),
  );
  expect(leakedCall).toBe(false);

  // Stop the live session -> checklist clears immediately.
  await page.evaluate(() =>
    window.liveTest.publish({ status: 'ended', cue: null }),
  );
  await expect(panel).toHaveCount(0);

  // Also verify export preview of the kept meeting has zero checklist text.
  await page.getByRole('button', { name: 'Meetings', exact: true }).click();
  await page
    .getByRole('button', { name: /^Harbor rollout sync · North W2/ })
    .click();
  await page
    .getByRole('button', { name: 'Export Markdown…', exact: true })
    .click();
  const exportDialog = page.getByRole('dialog');
  await expect(exportDialog).toBeVisible();
  await expect(exportDialog).not.toContainText('Loose ends');
  await expect(exportDialog).not.toContainText('covered this time');
  await exportDialog
    .getByRole('button', { name: 'Cancel', exact: true })
    .click();
});

test('unlink dissolves series below 2 members without modifying meeting; deletion invalidates stale series and checklist fail-closed', async ({
  page,
}) => {
  await seedTwoSimilarSeriesFixtures(page);

  // Link North W2 and North W1.
  await page
    .getByRole('button', { name: /^Harbor rollout sync · North W2/ })
    .click();
  await page
    .getByRole('button', { name: 'Link meetings', exact: true })
    .click();
  const dialog = page.getByRole('dialog', { name: 'Link meetings' });
  await dialog.getByLabel('Series name').fill('Harbor rollout (North)');
  await dialog
    .locator('label.series-picker-option-label', {
      hasText: 'Harbor rollout sync · North W1',
    })
    .locator('input[type="checkbox"]')
    .check();
  await dialog.getByRole('button', { name: 'Save links', exact: true }).click();

  // Unlink North W1 -> series drops below 2 and dissolves cleanly.
  await page
    .getByRole('button', { name: 'Unlink Harbor rollout sync · North W1' })
    .click();
  await expect(
    page.getByRole('heading', { level: 1, name: 'Meetings' }),
  ).toBeVisible();
  expect(await page.evaluate(() => window.historyTest.series().length)).toBe(0);
  // Original meeting is untouched.
  const northW1 = await page.evaluate(() =>
    window.historyTest
      .meetings()
      .find((m) => m.title === 'Harbor rollout sync · North W1'),
  );
  expect(northW1?.revision).toBe(1);

  // Link again, pick a question into checklist, then delete a source meeting externally.
  await page
    .getByRole('button', { name: /^Harbor rollout sync · North W2/ })
    .click();
  await page
    .getByRole('button', { name: 'Link meetings', exact: true })
    .click();
  const dialog2 = page.getByRole('dialog', { name: 'Link meetings' });
  await dialog2.getByLabel('Series name').fill('Harbor rollout (North)');
  await dialog2
    .locator('label.series-picker-option-label', {
      hasText: 'Harbor rollout sync · North W1',
    })
    .locator('input[type="checkbox"]')
    .check();
  await dialog2
    .getByRole('button', { name: 'Save links', exact: true })
    .click();

  await page
    .getByRole('checkbox', {
      name: 'Bring to next call: Will the pier signage ship before Friday?',
    })
    .check();

  // Delete North W1 while the series view is open.
  await page.evaluate(async () => {
    const target = window.historyTest
      .meetings()
      .find((m) => m.title === 'Harbor rollout sync · North W1');
    if (target) await window.historyTest.deleteExternal(target.id);
  });

  // Fail-closed exact message without leaking titles or excerpts.
  const alert = page.locator('.series-view [role="alert"]');
  await expect(alert).toBeVisible();
  await expect(alert).toContainText(
    'A source could not be verified after deletion. Open the series again.',
  );
  await expect(alert).not.toContainText('Harbor rollout');
  await expect(alert).not.toContainText('pier signage');

  // Switching to Notebook shows the invalidated alert and zero checklist items.
  await page.getByRole('button', { name: 'Notebook', exact: true }).click();
  const notebookPanel = page.getByRole('region', { name: 'Loose ends' });
  await expect(notebookPanel.getByRole('alert')).toContainText(
    'An open question left this list. Its meeting was deleted or its series changed.',
  );
  await expect(notebookPanel.locator('.loose-ends-item')).toHaveCount(0);
});

test('desktop and narrow layout (420px) touch targets and axe-core checks pass', async ({
  page,
}) => {
  await page.setViewportSize({ width: 1280, height: 860 });
  await seedTwoSimilarSeriesFixtures(page);

  await page
    .getByRole('button', { name: /^Harbor rollout sync · North W2/ })
    .click();
  await page
    .getByRole('button', { name: 'Link meetings', exact: true })
    .click();

  // Check axe-core on Link meetings dialog.
  const pickerAxe = await new AxeBuilder({ page })
    .include('.series-picker-dialog')
    .analyze();
  expect(pickerAxe.violations).toEqual([]);

  const dialog = page.getByRole('dialog', { name: 'Link meetings' });
  await dialog.getByLabel('Series name').fill('Harbor rollout (North)');
  await dialog
    .locator('label.series-picker-option-label', {
      hasText: 'Harbor rollout sync · North W1',
    })
    .locator('input[type="checkbox"]')
    .check();
  await dialog.getByRole('button', { name: 'Save links', exact: true }).click();

  // Check axe-core on Since last time view.
  const seriesAxe = await new AxeBuilder({ page })
    .include('.series-view')
    .analyze();
  expect(seriesAxe.violations).toEqual([]);

  // Pick a question and check axe-core on the Notebook Loose ends checklist.
  await page
    .getByRole('checkbox', {
      name: 'Bring to next call: Will the pier signage ship before Friday?',
    })
    .check();
  await page
    .getByRole('button', { name: 'Open Loose ends in notebook (1)' })
    .click();
  const checklistAxe = await new AxeBuilder({ page })
    .include('.loose-ends-panel')
    .analyze();
  expect(checklistAxe.violations).toEqual([]);

  // Narrow viewport (420px): >= 44px touch targets and zero horizontal overflow.
  const overflow = await overflowWhenResized(page, { width: 420, height: 820 });
  expect(overflow.firstFrame).toBeLessThanOrEqual(1);
  expect(overflow.settled).toBeLessThanOrEqual(1);
  const removeBtn = page.getByRole('button', {
    name: 'Remove loose end: Will the pier signage ship before Friday?',
  });
  const removeBox = await removeBtn.boundingBox();
  expect(removeBox?.height ?? 0).toBeGreaterThanOrEqual(44);
  expect(removeBox?.width ?? 0).toBeGreaterThanOrEqual(44);
});
