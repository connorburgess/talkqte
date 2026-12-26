import AxeBuilder from '@axe-core/playwright';
import { test, expect, type Page } from '@playwright/test';
import { standIn } from './fixtures/stand-in';
import type {} from './fixtures/native-meeting-history';

const VIEWPORTS = [
  { name: '1320x840', width: 1320, height: 840, narrow: false },
  { name: '800x660', width: 800, height: 660, narrow: false },
  { name: '390x844', width: 390, height: 844, narrow: true },
  { name: '320x660', width: 320, height: 660, narrow: true },
] as const;

const MERIDIAN_NOTES = [
  '## Decisions',
  '- Lock in the summer crate pallet sizes for both northern and southern docks.',
  '',
  '## Open questions',
  '- Will the updated pier signage and loading-bay wayfinding ship before Friday afternoon?',
  '- Who confirms the loading-bay key handoff with the overnight harbor crew?',
  '',
  '## Action items',
  '- Send revised crate pricing sheet before Thursday (transcript 0:08).',
  '- Share final pallet dimension sheet with the harbor warehouse team.',
  '- Unconfirmed Meridian shipping checklist item.',
].join('\n');

const HARBOR_NOTES = [
  '## Decisions',
  '- Keep the north dock closed until Tuesday.',
  '',
  '## Open questions',
  '- Do we need extra cones for the ferry lane during peak morning offload?',
  '',
  '## Action items',
  '- Confirm harbor permit renewal window.',
].join('\n');

const CEDAR_UNSTRUCTURED =
  'General recap without headings. Everything moved to next week.';

async function seedCombinedFixtures(page: Page) {
  await standIn(page);
  await page.evaluate(
    ({ meridian, harbor, cedar }) => {
      window.historyTest.add({
        title: 'Meridian supplier call · Week 2',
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
        title: 'Harbor planning call · Week 1',
        startedAtMs: 1_750_200_000_000,
        durationMs: 1_500_000,
        sources: 'microphone',
        notes: 'Personal Harbor notes.',
        meetingNotes: harbor,
        archived: true,
        cues: [],
        transcript: [
          {
            atMs: 12_000,
            text: 'Let us confirm the harbor permit renewal window.',
          },
        ],
      });
      window.historyTest.add({
        title: 'Cedar logistics check-in',
        startedAtMs: 1_750_100_000_000,
        durationMs: 1_200_000,
        sources: 'microphone',
        notes: 'Personal Cedar notes.',
        meetingNotes: cedar,
        cues: [],
        transcript: [{ atMs: 6_000, text: 'General recap.' }],
      });
    },
    {
      meridian: MERIDIAN_NOTES,
      harbor: HARBOR_NOTES,
      cedar: CEDAR_UNSTRUCTURED,
    },
  );
  await page.getByRole('button', { name: 'Meetings', exact: true }).click();
}

async function assertNoHorizontalOverflow(page: Page, context: string) {
  const overflow = await page.evaluate(
    () =>
      document.documentElement.scrollWidth -
      document.documentElement.clientWidth,
  );
  expect(overflow, `${context}: horizontal overflow`).toBeLessThanOrEqual(1);
}

async function assertNoOneSidedAccentBorders(page: Page, selector: string) {
  const violations = await page.evaluate((sel) => {
    const root = document.querySelector(sel);
    if (!root) return [];
    const checkedSelectors = [
      '.history-view-tabs',
      '.history-view-tab',
      '.series-list-section',
      '.series-list-item',
      '.series-item-row',
      '.series-note-cite',
      '.series-fallback',
      '.loose-ends-panel',
      '.loose-ends-item',
      '.loose-ends-alert',
      '.commitment-row',
      '.commitment-card',
      '.commitment-quote',
      '.commitment-status',
      '.commitment-meta-chip',
      '.commitment-cite-btn',
      '.commitments-toolbar',
    ];
    const problems: string[] = [];
    for (const targetSel of checkedSelectors) {
      const nodes = root.matches(targetSel)
        ? [root, ...root.querySelectorAll(targetSel)]
        : Array.from(root.querySelectorAll(targetSel));
      for (const el of nodes) {
        const cs = getComputedStyle(el);
        const widths = [
          parseFloat(cs.borderTopWidth),
          parseFloat(cs.borderRightWidth),
          parseFloat(cs.borderBottomWidth),
          parseFloat(cs.borderLeftWidth),
        ];
        const nonZero = widths.filter((w) => w > 0);
        if (nonZero.length > 0 && nonZero.length < 4) {
          problems.push(`${targetSel}: widths=${widths.join(',')}`);
        }
      }
    }
    return problems;
  }, selector);
  expect(violations).toEqual([]);
}

test('keyboard tab navigation, inline editor focus return, separate correction label, and stale Direction C styling', async ({
  page,
}) => {
  await page.setViewportSize({ width: 1320, height: 840 });
  await seedCombinedFixtures(page);

  // Meetings tablist supports WAI-ARIA roving tabIndex + Arrow/Home/End keys.
  const allMeetingsTab = page.getByRole('tab', { name: 'All meetings' });
  const commitmentsTab = page.getByRole('tab', { name: /Commitments/ });
  await expect(allMeetingsTab).toHaveAttribute('tabindex', '0');
  await expect(commitmentsTab).toHaveAttribute('tabindex', '-1');

  await allMeetingsTab.focus();
  await page.keyboard.press('ArrowRight');
  await expect(commitmentsTab).toHaveAttribute('aria-selected', 'true');
  await expect(commitmentsTab).toHaveAttribute('tabindex', '0');
  await expect(commitmentsTab).toBeFocused();

  await page.keyboard.press('Home');
  await expect(allMeetingsTab).toHaveAttribute('aria-selected', 'true');
  await expect(allMeetingsTab).toBeFocused();

  await page.keyboard.press('End');
  await expect(commitmentsTab).toHaveAttribute('aria-selected', 'true');
  await expect(commitmentsTab).toBeFocused();

  await page.keyboard.press('ArrowLeft');
  await expect(allMeetingsTab).toHaveAttribute('aria-selected', 'true');
  await expect(allMeetingsTab).toBeFocused();

  // Open Meridian supplier call and test inline editor focus return on Escape & Cancel.
  await page
    .locator('button.history-item', { hasText: 'Meridian supplier call' })
    .click();
  const firstRow = page.locator('.meeting-commitments .commitment-row').nth(0);
  const editConfirmBtn = firstRow.getByRole('button', {
    name: 'Edit & confirm',
  });
  await editConfirmBtn.click();
  await expect(firstRow.getByLabel('Owner (optional)')).toBeFocused();
  await page.keyboard.press('Escape');
  await expect(editConfirmBtn).toBeFocused();

  // Confirm with a separate wording correction and verify "Your correction" is distinct from "Quoted from notes".
  await editConfirmBtn.click();
  await firstRow.getByLabel('Owner (optional)').fill('Alex Chen');
  await firstRow.getByLabel('Due (optional)').fill('Thu 14 May');
  await firstRow
    .getByLabel('Corrected wording (optional)')
    .fill('Send updated Q3 crate pricing sheet to procurement');
  await firstRow.getByRole('button', { name: 'Confirm commitment' }).click();

  await expect(firstRow.locator('.commitment-correction-label')).toHaveText(
    'Your correction',
  );
  await expect(firstRow.locator('.commitment-quote-label')).toHaveText(
    'Quoted from notes',
  );
  await expect(
    firstRow.getByRole('button', { name: 'Edit', exact: true }),
  ).toBeFocused();

  // Edit notes to trigger stale "Needs reconfirmation" and verify Direction C warm surface + uniform border + axe.
  await page.getByRole('button', { name: 'Edit meeting notes' }).click();
  await page
    .getByLabel('Edit saved meeting notes')
    .fill(
      MERIDIAN_NOTES.replace(
        'before Thursday (transcript 0:08)',
        'before Friday (transcript 0:08)',
      ),
    );
  await page.getByRole('button', { name: 'Save edit' }).click();

  const staleRow = page.locator('.commitment-row.is-stale');
  await expect(staleRow).toBeVisible();
  await assertNoOneSidedAccentBorders(page, '.meeting-commitments');
  const staleAxe = await new AxeBuilder({ page })
    .include('.meeting-commitments')
    .analyze();
  expect(staleAxe.violations).toEqual([]);
});

test('multi-viewport (1320, 800, 390, 320) layout, 44px narrow touch targets, borders, and axe-core checks pass', async ({
  page,
}) => {
  test.setTimeout(90_000);
  await page.setViewportSize({ width: 1320, height: 840 });
  await seedCombinedFixtures(page);

  // Seed a corrected open commitment, a closed blank-meta commitment, a linked series, and 2 loose ends.
  await page
    .locator('button.history-item', { hasText: 'Meridian supplier call' })
    .click();
  const rows = page.locator('.meeting-commitments .commitment-row');
  await rows.nth(0).getByRole('button', { name: 'Edit & confirm' }).click();
  await rows.nth(0).getByLabel('Owner (optional)').fill('Alex Chen');
  await rows.nth(0).getByLabel('Due (optional)').fill('Thu 14 May');
  await rows
    .nth(0)
    .getByLabel('Corrected wording (optional)')
    .fill('Send updated Q3 crate pricing sheet to procurement');
  await rows.nth(0).getByRole('button', { name: 'Confirm commitment' }).click();
  await rows
    .nth(1)
    .getByRole('button', { name: 'Confirm', exact: true })
    .click();
  await rows.nth(1).getByRole('button', { name: 'Close' }).click();

  await page
    .getByRole('button', { name: 'Link meetings', exact: true })
    .click();
  const dialog = page.getByRole('dialog', { name: 'Link meetings' });
  await dialog.getByLabel('Series name').fill('Harbor rollout (North)');
  await dialog
    .locator('label.series-picker-option-label', {
      hasText: 'Harbor planning call',
    })
    .locator('input[type="checkbox"]')
    .check();
  await dialog
    .locator('label.series-picker-option-label', { hasText: 'Cedar logistics' })
    .locator('input[type="checkbox"]')
    .check();
  await dialog.getByRole('button', { name: 'Save links', exact: true }).click();

  await page
    .getByRole('checkbox', { name: /Will the updated pier signage/ })
    .check();
  await page
    .getByRole('checkbox', { name: /Who confirms the loading-bay key handoff/ })
    .check();

  await page
    .getByRole('button', { name: 'Back to meetings', exact: true })
    .click();

  for (const vp of VIEWPORTS) {
    await page.setViewportSize({ width: vp.width, height: vp.height });

    // 1) Meetings nav bar + Since last time series list
    await page.getByRole('button', { name: 'Meetings', exact: true }).click();
    await page.getByRole('tab', { name: 'All meetings' }).click();
    await assertNoHorizontalOverflow(page, `${vp.name} meetings-nav`);
    await assertNoOneSidedAccentBorders(page, '.history');
    expect(
      (await new AxeBuilder({ page }).include('.history').analyze()).violations,
    ).toEqual([]);

    // 2) Cross-meeting Commitments view (All filter active)
    await page.getByRole('tab', { name: /Commitments/ }).click();
    await page.getByRole('button', { name: 'All', exact: true }).click();
    await assertNoHorizontalOverflow(page, `${vp.name} commitments-view`);
    await assertNoOneSidedAccentBorders(page, '.commitments-view');
    expect(
      (await new AxeBuilder({ page }).include('.commitments-view').analyze())
        .violations,
    ).toEqual([]);

    if (vp.narrow) {
      const allBtnBox = await page
        .getByRole('button', { name: 'All', exact: true })
        .boundingBox();
      expect(allBtnBox?.width ?? 0).toBeGreaterThanOrEqual(44);
      expect(allBtnBox?.height ?? 0).toBeGreaterThanOrEqual(44);
    }

    // 3) Since last time view
    await page.getByRole('tab', { name: 'All meetings' }).click();
    await page
      .locator('.series-list-item', { hasText: 'Harbor rollout (North)' })
      .click();
    await assertNoHorizontalOverflow(page, `${vp.name} since-last-time`);
    await assertNoOneSidedAccentBorders(page, '.series-view');
    expect(
      (await new AxeBuilder({ page }).include('.series-view').analyze())
        .violations,
    ).toEqual([]);

    if (vp.narrow) {
      const citeBox = await page
        .locator('.series-note-cite')
        .first()
        .boundingBox();
      expect(citeBox?.height ?? 0).toBeGreaterThanOrEqual(44);
      const pickBox = await page
        .locator('.series-item-pick')
        .first()
        .boundingBox();
      expect(pickBox?.width ?? 0).toBeGreaterThanOrEqual(44);
      expect(pickBox?.height ?? 0).toBeGreaterThanOrEqual(44);
    }

    // 4) Meeting detail + Confirm commitments + Link meetings picker dialog
    await page
      .getByRole('button', { name: 'Back to meetings', exact: true })
      .click();
    await page
      .locator('button.history-item', { hasText: 'Meridian supplier call' })
      .click();
    await assertNoHorizontalOverflow(page, `${vp.name} meeting-commitments`);
    await assertNoOneSidedAccentBorders(page, '.meeting-commitments');
    expect(
      (await new AxeBuilder({ page }).include('.meeting-commitments').analyze())
        .violations,
    ).toEqual([]);

    await page
      .getByRole('button', { name: 'Link meetings', exact: true })
      .click();
    await assertNoHorizontalOverflow(page, `${vp.name} series-picker`);
    expect(
      (
        await new AxeBuilder({ page })
          .include('.series-picker-dialog')
          .analyze()
      ).violations,
    ).toEqual([]);
    if (vp.narrow) {
      const closeBox = await page
        .getByRole('button', { name: 'Close Link meetings' })
        .boundingBox();
      expect(closeBox?.height ?? 0).toBeGreaterThanOrEqual(44);
    }
    await page.getByRole('button', { name: 'Cancel', exact: true }).click();
    await page
      .getByRole('button', { name: 'Back to meetings', exact: true })
      .click();

    // 5) Notebook Loose ends checklist
    await page.getByRole('button', { name: 'Notebook', exact: true }).click();
    await assertNoHorizontalOverflow(page, `${vp.name} loose-ends`);
    await assertNoOneSidedAccentBorders(page, '.loose-ends-panel');
    expect(
      (await new AxeBuilder({ page }).include('.loose-ends-panel').analyze())
        .violations,
    ).toEqual([]);
    if (vp.narrow) {
      const clearBox = await page.locator('.loose-ends-clear').boundingBox();
      expect(clearBox?.width ?? 0).toBeGreaterThanOrEqual(44);
      expect(clearBox?.height ?? 0).toBeGreaterThanOrEqual(44);
      const removeBox = await page
        .locator('.loose-ends-remove')
        .first()
        .boundingBox();
      expect(removeBox?.width ?? 0).toBeGreaterThanOrEqual(44);
      expect(removeBox?.height ?? 0).toBeGreaterThanOrEqual(44);
    }
  }
});
