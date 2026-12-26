import AxeBuilder from '@axe-core/playwright';
import { test, expect, type Page } from '@playwright/test';
import { holdKey } from './fixtures/held-keys';
import { standIn } from './fixtures/stand-in';
import type {} from './fixtures/native-meeting-history';

const MERIDIAN_NOTES = [
  '## Decisions',
  '- Lock in the summer crate pallet sizes.',
  '',
  '## Action items',
  '- Send revised crate pricing sheet before Thursday (transcript 0:08).',
  '- Unconfirmed Meridian shipping checklist item.',
].join('\n');

const HARBOR_NOTES = [
  '## Decisions',
  '- Keep the north dock closed until Tuesday.',
  '',
  '## Action items',
  '- Share pallet specs with the harbor warehouse team.',
  '- Confirm harbor permit renewal window.',
].join('\n');

const CEDAR_NOTES = [
  '## Decisions',
  '- Standardize badge handoffs at the west gate.',
  '',
  '## Action items',
  '- Book north loading bay inspection.',
  '- Unconfirmed Cedar signage follow-up.',
].join('\n');

async function seedThreeCalls(page: Page) {
  await standIn(page);
  await page.evaluate(
    ({ meridian, harbor, cedar }) => {
      window.historyTest.add({
        title: 'Meridian supplier call',
        startedAtMs: 1_750_300_000_000,
        durationMs: 1_800_000,
        sources: 'microphone',
        notes: 'Personal Meridian scratchpad.',
        meetingNotes: meridian,
        cues: [],
        transcript: [
          {
            atMs: 8_000,
            text: 'I will send the revised crate pricing sheet before Thursday.',
          },
        ],
      });
      window.historyTest.add({
        title: 'Harbor planning call',
        startedAtMs: 1_750_200_000_000,
        durationMs: 1_500_000,
        sources: 'microphone',
        notes: 'Personal Harbor notes.',
        meetingNotes: harbor,
        cues: [],
        transcript: [
          {
            atMs: 12_000,
            text: 'Let us confirm the harbor permit renewal window.',
          },
        ],
      });
      window.historyTest.add({
        title: 'Cedar review',
        startedAtMs: 1_750_100_000_000,
        durationMs: 1_200_000,
        sources: 'microphone',
        notes: 'Personal Cedar notes.',
        meetingNotes: cedar,
        cues: [],
        transcript: [
          {
            atMs: 6_000,
            text: 'Book the north loading bay inspection this week.',
          },
        ],
      });
    },
    { meridian: MERIDIAN_NOTES, harbor: HARBOR_NOTES, cedar: CEDAR_NOTES },
  );
  await page.getByRole('button', { name: 'Meetings', exact: true }).click();
}

async function openMeetingRow(page: Page, title: string) {
  await page.locator('button.history-item', { hasText: title }).click();
}

async function reloadWithCurrentMeetings(page: Page) {
  const snapshot = await page.evaluate(() => window.historyTest.meetings());
  await page.addInitScript((saved) => {
    (window as typeof window & { standInMeetings?: unknown }).standInMeetings =
      saved;
  }, snapshot);
  await page.reload();
  await page.getByRole('button', { name: 'Meetings', exact: true }).click();
}

test('three fictional calls: confirm 4 of 6, correct 1 without overwriting quote, close 1, reload to 3 open & 1 closed with exact note-line jump', async ({
  page,
}) => {
  await seedThreeCalls(page);

  // 1) Meridian supplier call: confirm action 1 with separate correction; leave action 2 unconfirmed.
  await openMeetingRow(page, 'Meridian supplier call');
  const meridianPanel = page.locator('.meeting-commitments');
  await expect(meridianPanel).toBeVisible();
  const meridianRows = meridianPanel.locator('.commitment-row');
  await expect(meridianRows).toHaveCount(2);

  await meridianRows
    .nth(0)
    .getByRole('button', { name: 'Edit & confirm' })
    .click();
  await meridianRows.nth(0).getByLabel('Owner (optional)').fill('Alex Chen');
  await meridianRows.nth(0).getByLabel('Due (optional)').fill('Thu 14 May');
  await meridianRows
    .nth(0)
    .getByLabel('Corrected wording (optional)')
    .fill('Send updated Q3 crate pricing sheet to procurement');
  await meridianRows
    .nth(0)
    .getByRole('button', { name: 'Confirm commitment' })
    .click();

  // Separate correction shown alongside immutable quote.
  await expect(meridianRows.nth(0)).toContainText(
    'Send updated Q3 crate pricing sheet to procurement',
  );
  await expect(meridianRows.nth(0).locator('.commitment-quote')).toContainText(
    'Send revised crate pricing sheet before Thursday (transcript 0:08).',
  );
  await expect(meridianRows.nth(1)).toContainText('Unconfirmed');

  await page.getByRole('button', { name: 'Back to meetings' }).click();

  // 2) Harbor planning call: confirm both actions (one with owner "Alex", one with blank owner/due).
  await openMeetingRow(page, 'Harbor planning call');
  const harborRows = page.locator('.meeting-commitments .commitment-row');
  await expect(harborRows).toHaveCount(2);

  await harborRows
    .nth(0)
    .getByRole('button', { name: 'Edit & confirm' })
    .click();
  await harborRows.nth(0).getByLabel('Owner (optional)').fill('Alex');
  await harborRows
    .nth(0)
    .getByRole('button', { name: 'Confirm commitment' })
    .click();

  // Second action confirmed with no owner and no due date (must stay blank).
  await harborRows
    .nth(1)
    .getByRole('button', { name: 'Confirm', exact: true })
    .click();
  await expect(harborRows.nth(1)).toContainText('Open');

  await page.getByRole('button', { name: 'Back to meetings' }).click();

  // 3) Cedar review: confirm action 1 and close it; leave action 2 unconfirmed.
  await openMeetingRow(page, 'Cedar review');
  const cedarRows = page.locator('.meeting-commitments .commitment-row');
  await expect(cedarRows).toHaveCount(2);

  await cedarRows
    .nth(0)
    .getByRole('button', { name: 'Confirm', exact: true })
    .click();
  await cedarRows.nth(0).getByRole('button', { name: 'Close' }).click();
  await expect(cedarRows.nth(0)).toContainText('Closed');
  await expect(cedarRows.nth(1)).toContainText('Unconfirmed');

  // Full reload to verify persistence: 3 open, 1 closed, 0 unconfirmed.
  await reloadWithCurrentMeetings(page);
  const commitmentsTab = page.getByRole('tab', { name: /Commitments/ });
  await expect(commitmentsTab).toContainText('3');
  await commitmentsTab.click();

  // Open filter (default): exactly 3 open commitments.
  await expect(page.locator('.commitments-summary')).toHaveText(
    '3 open commitments',
  );
  const openCards = page.locator('.commitment-card');
  await expect(openCards).toHaveCount(3);

  // Unconfirmed items never appear.
  await expect(page.locator('.commitments-view')).not.toContainText(
    'Unconfirmed Meridian shipping checklist item.',
  );
  await expect(page.locator('.commitments-view')).not.toContainText(
    'Unconfirmed Cedar signage follow-up.',
  );

  // Corrected item preserves immutable quote separately.
  const correctedCard = openCards.filter({
    hasText: 'Send updated Q3 crate pricing sheet to procurement',
  });
  await expect(correctedCard).toHaveCount(1);
  await expect(correctedCard.locator('.commitment-quote')).toContainText(
    'Send revised crate pricing sheet before Thursday (transcript 0:08).',
  );
  await expect(correctedCard).toContainText('Alex Chen');
  await expect(correctedCard).toContainText('Thu 14 May');

  // Missing owner & due stay blank (no Owner or Due chips rendered).
  const blankMetaCard = openCards.filter({
    hasText: 'Confirm harbor permit renewal window.',
  });
  await expect(blankMetaCard).toHaveCount(1);
  await expect(blankMetaCard.locator('.commitment-meta-chip')).toHaveCount(0);

  // Closed filter: exactly 1 closed commitment.
  await page.getByRole('button', { name: 'Closed', exact: true }).click();
  await expect(page.locator('.commitments-summary')).toHaveText(
    '1 closed commitment',
  );
  await expect(page.locator('.commitment-card')).toHaveCount(1);
  await expect(page.locator('.commitment-card').first()).toContainText(
    'Book north loading bay inspection.',
  );
  await expect(page.locator('.commitment-card').first()).toContainText(
    'Cedar review',
  );

  // All filter: 4 total, still excluding the 2 unconfirmed actions.
  await page.getByRole('button', { name: 'All', exact: true }).click();
  await expect(page.locator('.commitments-summary')).toHaveText(
    '4 commitments',
  );
  await expect(page.locator('.commitments-view')).not.toContainText(
    'Unconfirmed Meridian shipping checklist item.',
  );
  await expect(page.locator('.commitments-view')).not.toContainText(
    'Unconfirmed Cedar signage follow-up.',
  );

  // Exact-match person filter: "Alex" and "Alex Chen" stay strictly separate.
  const personSelect = page.getByLabel('Person');
  const options = await personSelect.locator('option').allTextContents();
  expect(options).toEqual(['All people', 'Alex', 'Alex Chen']);

  await personSelect.selectOption('Alex');
  await expect(page.locator('.commitment-card')).toHaveCount(1);
  await expect(page.locator('.commitment-card').first()).toContainText(
    'Share pallet specs with the harbor warehouse team.',
  );

  await personSelect.selectOption('Alex Chen');
  await expect(page.locator('.commitment-card')).toHaveCount(1);
  await expect(page.locator('.commitment-card').first()).toContainText(
    'Send updated Q3 crate pricing sheet to procurement',
  );

  // Citation jump to exact saved note line highlights line 5 and offers Back to commitments.
  await page
    .locator('.commitment-card')
    .first()
    .getByRole('button', { name: 'Saved note · line 5' })
    .click();

  const citedLine = page.locator(
    '.saved-meeting-notes:not(.saved-notes-regeneration) [data-note-line="5"].is-cited-note-line',
  );
  await expect(citedLine).toBeVisible();
  await expect(citedLine).toContainText(
    'Send revised crate pricing sheet before Thursday',
  );
  await expect(citedLine).toBeFocused();

  await page.getByRole('button', { name: 'Back to commitments' }).click();
  await expect(page.getByRole('tab', { name: /Commitments/ })).toHaveAttribute(
    'aria-selected',
    'true',
  );
});

test('editing underlying kept notes marks commitment stale, removes it from active list, and allows fresh confirmation', async ({
  page,
}) => {
  await seedThreeCalls(page);

  await openMeetingRow(page, 'Cedar review');
  const cedarRows = page.locator('.meeting-commitments .commitment-row');
  await cedarRows
    .nth(0)
    .getByRole('button', { name: 'Confirm', exact: true })
    .click();

  // Verify it appears in Commitments first.
  await page.getByRole('button', { name: 'Back to meetings' }).click();
  await page.getByRole('tab', { name: /Commitments/ }).click();
  await expect(page.locator('.commitment-card')).toHaveCount(1);

  // Reopen Cedar review and edit the kept meeting notes.
  await page.getByRole('tab', { name: 'All meetings' }).click();
  await openMeetingRow(page, 'Cedar review');
  await page.getByRole('button', { name: 'Edit meeting notes' }).click();
  await page
    .getByLabel('Edit saved meeting notes')
    .fill(
      [
        '## Decisions',
        '- Standardize badge handoffs at the west gate.',
        '',
        '## Action items',
        '- Book north and south loading bay inspections.',
      ].join('\n'),
    );
  await page.getByRole('button', { name: 'Save edit' }).click();

  // Old confirmation is flagged Needs reconfirmation; updated action is Unconfirmed.
  const panel = page.locator('.meeting-commitments');
  await expect(panel.getByText('Needs reconfirmation (1)')).toBeVisible();
  await expect(panel.locator('.commitment-row.is-stale')).toContainText(
    'Book north loading bay inspection.',
  );

  // The badge and the active list both exclude the stale commitment.
  await page.getByRole('button', { name: 'Back to meetings' }).click();
  await expect(page.getByRole('tab', { name: /Commitments/ })).toHaveText(
    'Commitments',
  );
  await page.getByRole('tab', { name: /Commitments/ }).click();
  await expect(page.locator('.commitment-card')).toHaveCount(0);

  // Return to Cedar review, remove the stale record, and freshly confirm the edited action.
  await page.getByRole('tab', { name: 'All meetings' }).click();
  await openMeetingRow(page, 'Cedar review');
  await page
    .locator('.commitment-row.is-stale')
    .getByRole('button', { name: 'Remove' })
    .click();
  await expect(page.locator('.commitment-row.is-stale')).toHaveCount(0);

  await page
    .locator('.meeting-commitments .commitment-row')
    .first()
    .getByRole('button', { name: 'Confirm', exact: true })
    .click();

  await page.getByRole('button', { name: 'Back to meetings' }).click();
  await page.getByRole('tab', { name: /Commitments/ }).click();
  await expect(page.locator('.commitment-card')).toHaveCount(1);
  await expect(page.locator('.commitment-card').first()).toContainText(
    'Book north and south loading bay inspections.',
  );
});

test('single meeting delete and Delete all meetings remove commitments, corrections, closed history, and person-filter entries across reload', async ({
  page,
}) => {
  await seedThreeCalls(page);

  // Confirm 1 corrected commitment on Meridian (owner "Alex Chen") and 1 closed commitment on Cedar (owner "Morgan").
  await openMeetingRow(page, 'Meridian supplier call');
  await page
    .locator('.meeting-commitments .commitment-row')
    .first()
    .getByRole('button', { name: 'Edit & confirm' })
    .click();
  await page.getByLabel('Owner (optional)').fill('Alex Chen');
  await page.getByRole('button', { name: 'Confirm commitment' }).click();
  await page.getByRole('button', { name: 'Back to meetings' }).click();

  await openMeetingRow(page, 'Cedar review');
  const cedarFirst = page
    .locator('.meeting-commitments .commitment-row')
    .first();
  await cedarFirst.getByRole('button', { name: 'Edit & confirm' }).click();
  await cedarFirst.getByLabel('Owner (optional)').fill('Morgan');
  await cedarFirst.getByRole('button', { name: 'Confirm commitment' }).click();
  await cedarFirst.getByRole('button', { name: 'Close' }).click();

  // Delete Cedar review.
  await page.getByRole('button', { name: 'Delete meeting…' }).click();
  await page
    .getByRole('button', { name: 'Delete meeting', exact: true })
    .click();

  // Reload and verify Cedar's closed commitment and "Morgan" vanish, while Meridian's stays intact.
  await reloadWithCurrentMeetings(page);
  await page.getByRole('tab', { name: /Commitments/ }).click();
  await page.getByRole('button', { name: 'All', exact: true }).click();

  await expect(page.locator('.commitment-card')).toHaveCount(1);
  await expect(page.locator('.commitment-card').first()).toContainText(
    'Meridian supplier call',
  );
  await expect(page.locator('.commitments-view')).not.toContainText(
    'Cedar review',
  );
  const ownersAfterSingleDelete = await page
    .getByLabel('Person')
    .locator('option')
    .allTextContents();
  expect(ownersAfterSingleDelete).toEqual(['All people', 'Alex Chen']);

  // Delete all meetings in Settings.
  await page.getByRole('button', { name: 'Settings', exact: true }).click();
  await page
    .getByRole('navigation', { name: 'Settings sections' })
    .getByRole('link', { name: 'Meetings & storage', exact: true })
    .click();
  const meetingsSection = page.getByRole('region', { name: 'Meetings' });
  await meetingsSection
    .getByRole('button', { name: 'Delete all meetings…' })
    .click();
  await meetingsSection
    .getByRole('button', { name: 'Delete all meetings', exact: true })
    .click();
  await expect(meetingsSection.getByRole('status').last()).toHaveText(
    'All saved meetings deleted.',
  );

  // Reload and verify everything is gone.
  await reloadWithCurrentMeetings(page);
  await page.getByRole('tab', { name: /Commitments/ }).click();
  await page.getByRole('button', { name: 'All', exact: true }).click();
  await expect(page.locator('.commitment-card')).toHaveCount(0);
  const ownersAfterDeleteAll = await page
    .getByLabel('Person')
    .locator('option')
    .allTextContents();
  expect(ownersAfterDeleteAll).toEqual(['All people']);
});

test('accessibility, narrow 390px layout without horizontal overflow, and zero one-sided accent borders', async ({
  page,
}) => {
  await page.setViewportSize({ width: 390, height: 844 });
  await seedThreeCalls(page);

  await openMeetingRow(page, 'Meridian supplier call');
  await page
    .locator('.meeting-commitments .commitment-row')
    .first()
    .getByRole('button', { name: 'Edit & confirm' })
    .click();
  await page.getByLabel('Owner (optional)').fill('Alex Chen');
  await page.getByLabel('Due (optional)').fill('Fri 15 May');
  await page
    .getByLabel('Corrected wording (optional)')
    .fill('Send final crate pricing');
  await page.getByRole('button', { name: 'Confirm commitment' }).click();

  // Check overflow & axe on meeting detail with commitments panel.
  const detailOverflow = await page.evaluate(
    () =>
      document.documentElement.scrollWidth >
      document.documentElement.clientWidth,
  );
  expect(detailOverflow).toBe(false);

  const detailAxe = await new AxeBuilder({ page })
    .include('.meeting-commitments')
    .analyze();
  expect(detailAxe.violations).toEqual([]);

  // Switch to Commitments tab at 390px and check overflow, axe, and borders.
  await page.getByRole('button', { name: 'Back to meetings' }).click();
  await page.getByRole('tab', { name: /Commitments/ }).click();
  await expect(page.locator('.commitment-card')).toHaveCount(1);

  const listOverflow = await page.evaluate(
    () =>
      document.documentElement.scrollWidth >
      document.documentElement.clientWidth,
  );
  expect(listOverflow).toBe(false);

  const listAxe = await new AxeBuilder({ page })
    .include('.commitments-view')
    .analyze();
  expect(listAxe.violations).toEqual([]);

  // Verify zero one-sided accent borders on commitment cards, quotes, badges, and tabs.
  const oneSidedViolations = await page.evaluate(() => {
    const selectors = [
      '.history-view-tabs',
      '.history-view-tab',
      '.commitment-card',
      '.commitment-quote',
      '.commitment-status',
      '.commitment-meta-chip',
      '.commitments-toolbar',
    ];
    const problems: string[] = [];
    for (const sel of selectors) {
      for (const el of document.querySelectorAll(sel)) {
        const cs = getComputedStyle(el);
        const widths = [
          parseFloat(cs.borderTopWidth),
          parseFloat(cs.borderRightWidth),
          parseFloat(cs.borderBottomWidth),
          parseFloat(cs.borderLeftWidth),
        ];
        const nonZero = widths.filter((w) => w > 0);
        if (nonZero.length > 0 && nonZero.length < 4) {
          problems.push(`${sel}: widths=${widths.join(',')}`);
        }
      }
    }
    return problems;
  });
  expect(oneSidedViolations).toEqual([]);
});

test('the open commitments count comes with the listing, whatever the search, and ignores a pre-deletion reply', async ({
  page,
}) => {
  await seedThreeCalls(page);
  await openMeetingRow(page, 'Meridian supplier call');
  await page
    .locator('.meeting-commitments .commitment-row')
    .first()
    .getByRole('button', { name: 'Confirm', exact: true })
    .click();
  await page.getByRole('button', { name: 'Back to meetings' }).click();
  const tab = page.getByRole('tab', { name: /Commitments/ });
  await expect(tab).toContainText('1');
  const rows = page.locator('button.history-item');

  // A listing read before the next deletion, still counting the commitment.
  await page.evaluate(async () => {
    const history = window.historyTest;
    history.holdNextListing();
    await history.deleteExternal(
      history.meetings().find((m) => m.title === 'Cedar review')!.id,
    );
  });
  await page.waitForFunction(() => window.historyTest.listingHeld());

  const search = page.getByRole('searchbox', { name: 'Search meetings' });
  await search.fill('harbor');
  await expect(rows).toHaveCount(1);
  await expect(rows).toContainText('Harbor planning call');
  await expect(tab).toContainText('1');
  await expect(search).toBeFocused();

  await page.evaluate(async () => {
    const history = window.historyTest;
    await history.deleteExternal(
      history.meetings().find((m) => m.title === 'Meridian supplier call')!.id,
    );
  });
  await expect(tab).toHaveText('Commitments');
  await page.evaluate(async () => {
    window.historyTest.releaseListing();
    await new Promise(requestAnimationFrame);
    await new Promise(requestAnimationFrame);
  });
  await expect(tab).toHaveText('Commitments');
  await expect(rows).toHaveCount(1);

  // A second read of every meeting would keep the next search waiting on it.
  // The meeting that was opened read its own commitments, and only its own.
  const reads = await page.evaluate(() =>
    window.historyTest.calls
      .filter((call) => call.command === 'list_meeting_commitments')
      .map(
        (call) =>
          (call.args as { filter?: { meetingId?: string } }).filter
            ?.meetingId ?? null,
      ),
  );
  expect(reads.filter((meeting) => meeting === null)).toEqual([]);
  expect(new Set(reads).size).toBe(1);
});

test('unavailable saved history closes the open meeting', async ({ page }) => {
  await seedThreeCalls(page);
  await openMeetingRow(page, 'Meridian supplier call');
  const heading = page.getByRole('heading', {
    name: 'Meridian supplier call',
    level: 1,
  });
  await expect(heading).toBeVisible();
  await page.evaluate(async () => {
    const history = window.historyTest;
    history.setAvailability('unavailable');
    await history.deleteExternal(
      history.meetings().find((m) => m.title === 'Cedar review')!.id,
    );
  });
  await expect(
    page.getByText('Meetings are not available in this launch.'),
  ).toBeVisible();
  await expect(heading).toHaveCount(0);
});

test('a commitment that leaves the list hands focus to the next one, and a held Edit saves nothing', async ({
  page,
}) => {
  await standIn(page);
  await page.evaluate(() => {
    window.historyTest.add({
      title: 'Fictional orchard call',
      startedAtMs: 1_750_300_000_000,
      durationMs: 1_800_000,
      sources: 'microphone',
      notes: '',
      meetingNotes: '## Action items\n- Prune.\n- Water.\n- Mulch.',
      notesRevision: 1,
      commitments: ['Prune.', 'Water.', 'Mulch.'].map((text, index) => ({
        actionId: `o${index}`,
        notesRevision: 1,
        sources: [
          {
            kind: 'note' as const,
            lineNumber: index + 2,
            sectionHeading: 'Action items',
            lineText: `- ${text}`,
          },
        ],
        quotedText: text,
        status: 'open' as const,
        confirmedAtMs: 1_750_400_000_000 - index,
        updatedAtMs: 1_750_400_000_000 - index,
      })),
      cues: [],
      transcript: [{ atMs: 8_000, text: 'Fictional: the trees.' }],
    });
  });
  await page.getByRole('button', { name: 'Meetings', exact: true }).click();
  await page.getByRole('tab', { name: /Commitments/ }).click();
  const cards = page.locator('.commitment-card');
  await expect(cards).toHaveCount(3);
  const press = (at: number, name: string) =>
    cards.nth(at).getByRole('button', { name, exact: true });

  await press(0, 'Edit').focus();
  await holdKey(page);
  await expect(page.getByLabel('Owner (optional)')).toBeFocused();
  await page.keyboard.press('Escape');
  // The focus goes back to Edit a moment later.
  await expect(press(0, 'Edit')).toBeFocused();

  await press(0, 'Close').focus();
  await holdKey(page);
  await expect(cards).toHaveCount(2);
  await expect(cards.nth(0)).toBeFocused();
  await press(1, 'Remove').press('Enter');
  await expect(cards).toHaveCount(1);
  await expect(page.getByRole('button', { name: 'Undo' })).toBeFocused();
  await press(0, 'Close').press('Enter');
  await expect(cards).toHaveCount(0);
  await expect(
    page.getByRole('button', { name: 'Open', exact: true }),
  ).toBeFocused();
});

test('in a saved meeting a held Confirm does not open its form, and removing hands focus to Undo', async ({
  page,
}) => {
  await seedThreeCalls(page);
  await openMeetingRow(page, 'Harbor planning call');
  const panel = page.locator('.meeting-commitments');
  const rows = panel.locator('.commitment-row');
  const press = (at: number, name: string) =>
    rows.nth(at).getByRole('button', { name, exact: true });

  await press(0, 'Confirm').focus();
  await holdKey(page);
  await expect(press(0, 'Edit')).toBeFocused();
  await expect(panel.locator('form')).toHaveCount(0);
  await press(1, 'Confirm').press('Enter');
  await expect(press(1, 'Edit')).toBeFocused();

  // The row stays, unconfirmed again.
  const undo = panel.getByRole('button', { name: 'Undo' });
  await press(1, 'Remove').press('Enter');
  await expect(rows.nth(1)).toContainText('Unconfirmed');
  await expect(undo).toBeFocused();

  // Confirmed again, then both need confirming once the notes change, and
  // the notes have no action item left.
  await press(1, 'Confirm').press('Enter');
  await expect(press(1, 'Edit')).toBeFocused();
  await page.getByRole('button', { name: 'Edit meeting notes' }).click();
  await page
    .getByLabel('Edit saved meeting notes')
    .fill('## Decisions\n- Keep the north dock closed until Tuesday.');
  await page.getByRole('button', { name: 'Save edit' }).click();
  await expect(panel.locator('.commitment-row.is-stale')).toHaveCount(2);
  // Saving hands the focus to the notes a moment later.
  await expect(
    page.getByRole('heading', { name: 'Meeting notes', exact: true }),
  ).toBeFocused();
  await press(0, 'Remove').focus();
  await holdKey(page);
  await expect(rows).toHaveCount(1);
  await expect(undo).toBeFocused();
  // The last one leaves the section with Undo alone.
  await press(0, 'Remove').press('Enter');
  await expect(rows).toHaveCount(0);
  await expect(undo).toBeFocused();
});

test('a double click on Remove under Needs reconfirmation removes one commitment', async ({
  page,
}) => {
  await seedThreeCalls(page);
  await openMeetingRow(page, 'Harbor planning call');
  const panel = page.locator('.meeting-commitments');
  const rows = panel.locator('.commitment-row');
  await page.getByRole('button', { name: 'Edit meeting notes' }).click();
  await page
    .getByLabel('Edit saved meeting notes')
    .fill(`${HARBOR_NOTES}\n- Order harbor paint.`);
  await page.getByRole('button', { name: 'Save edit' }).click();
  await expect(rows).toHaveCount(3);
  for (const at of [0, 1, 2])
    await rows
      .nth(at)
      .getByRole('button', { name: 'Confirm', exact: true })
      .click();
  await page.getByRole('button', { name: 'Edit meeting notes' }).click();
  await page
    .getByLabel('Edit saved meeting notes')
    .fill('## Decisions\n- Keep the north dock closed until Tuesday.');
  await page.getByRole('button', { name: 'Save edit' }).click();
  await expect(rows).toHaveCount(3);
  // The first removal adds the line with Undo, which moves the rows down.
  const remove = rows.first().getByRole('button', { name: 'Remove' });
  await remove.click();
  await expect(rows).toHaveCount(2);
  await page.waitForTimeout(650);

  // The second click comes when the next row is already under the pointer.
  await remove.scrollIntoViewIfNeeded();
  const { x, y, width, height } = (await remove.boundingBox())!;
  const spot = [x + width / 2, y + height / 2] as const;
  await page.mouse.click(...spot);
  await expect(rows).toHaveCount(1);
  const next = (await remove.boundingBox())!;
  expect(spot[1]).toBeGreaterThan(next.y);
  expect(spot[1]).toBeLessThan(next.y + next.height);
  await page.mouse.down({ clickCount: 2 });
  await page.mouse.up({ clickCount: 2 });
  await page.waitForTimeout(300);
  await expect(rows).toHaveCount(1);

  // A press of its own removes the other.
  await page.waitForTimeout(650);
  await remove.click();
  await expect(rows).toHaveCount(0);
});
