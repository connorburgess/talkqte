import AxeBuilder from '@axe-core/playwright';
import { expect, test, type Page } from '@playwright/test';

async function openHarness(page: Page, query = '') {
  await page.route('**/*', async (route) => {
    if (route.request().resourceType() !== 'document') return route.continue();
    const response = await route.fetch();
    await route.fulfill({
      response,
      body: (await response.text()).replace(
        '/src/main.tsx',
        '/tests/fixtures/context-integrations-harness.tsx',
      ),
    });
  });
  await page.goto(`/${query}`);
  await expect(
    page.getByRole('heading', {
      name: 'Granola & Fireflies Context Integrations',
    }),
  ).toBeVisible();
}

async function axeViolations(page: Page) {
  const result = await new AxeBuilder({ page })
    .withTags([
      'wcag2a',
      'wcag2aa',
      'wcag21a',
      'wcag21aa',
      'wcag22aa',
      'best-practice',
    ])
    .analyze();
  return result.violations.map(
    (v) =>
      `${v.id} (${v.impact}): ${v.nodes.map((n) => n.target.join(' ')).join(', ')}`,
  );
}

test('unactivated backend clearly labels Designed, not built and disables live controls', async ({
  page,
}) => {
  await openHarness(page, '?activated=false');

  await expect(
    page.getByText('Automatic sync is not available yet'),
  ).toBeVisible();
  await expect(
    page.getByRole('switch', {
      name: /Opt-in continual local archive sync \(Granola\)/i,
    }),
  ).toBeDisabled();
  await expect(
    page.getByRole('button', { name: 'Delete local Granola archive…' }),
  ).toBeDisabled();

  // Outbound and embedded vendor cues stay explicitly labeled Designed, not built / Unverified,
  // folded into one closed disclosure so they never read as settings.
  const planned = page.locator('details.ci-planned');
  await expect(planned).not.toHaveAttribute('open', '');
  await planned
    .getByText('Planned, not built: sharing cues with Granola and Fireflies')
    .click();
  await expect(
    page.getByRole('heading', {
      name: 'Outbound Cues & Embedded Vendor Display',
    }),
  ).toBeVisible();
  await expect(page.getByText(/AskFred Custom MCP Connector/i)).toBeVisible();
  await expect(
    page.getByText(
      /Neither Granola nor Fireflies currently establishes a third-party live cue renderer/i,
    ),
  ).toBeVisible();
});

test('separates Disconnect from Delete local archive and preserves local records on disconnect', async ({
  page,
}) => {
  await openHarness(page, '?activated=true');

  const granolaCard = page.locator('article[data-provider="granola"]');
  await expect(granolaCard).toContainText('2 meetings');

  // Disconnect opens inline confirmation explaining local archive is preserved
  await granolaCard.getByRole('button', { name: 'Disconnect…' }).click();
  const disconnectConfirm = granolaCard.getByRole('group', {
    name: 'Confirm disconnecting Granola',
  });
  await expect(disconnectConfirm).toContainText(
    '2 locally archived Granola meetings',
  );
  await disconnectConfirm
    .getByRole('button', { name: 'Disconnect Granola' })
    .click();

  // Disconnected state STILL retains the 2 local meetings
  await expect(granolaCard).toHaveAttribute('data-sync-state', 'disconnected');
  await expect(granolaCard).toContainText('2 meetings');

  // Separate explicit Delete local archive flow removes local records only
  await granolaCard
    .getByRole('button', { name: 'Delete local Granola archive…' })
    .click();
  const deleteConfirm = granolaCard.getByRole('group', {
    name: 'Confirm deleting local Granola archive',
  });
  await expect(deleteConfirm).toContainText(
    'Delete all 2 local Granola meetings',
  );
  await deleteConfirm
    .getByRole('button', { name: 'Delete 2 local meetings' })
    .click();

  await expect(granolaCard).toContainText('0 meetings');
  // Library now lists only the 2 Fireflies records
  await expect(page.getByText('Showing 2 of 2 meetings.')).toBeVisible();
});

test('displays rate-limit backoff, fetching stoppable progress, failed offline, and reconnectRequired states', async ({
  page,
}) => {
  // Fireflies fixture starts in backoff honoring daily Retry-After
  await openHarness(page, '?activated=true&granolaState=fetching');

  const granolaCard = page.locator('article[data-provider="granola"]');
  await expect(granolaCard.getByRole('progressbar')).toBeVisible();
  await granolaCard.getByRole('button', { name: 'Stop scan' }).click();
  await expect(granolaCard).toHaveAttribute('data-sync-state', 'paused');

  const firefliesCard = page.locator('article[data-provider="fireflies"]');
  await expect(firefliesCard).toContainText(
    'Rate limit active — honoring provider Retry-After',
  );
  await expect(firefliesCard).toContainText('2026-11-30 00:00 UTC');
  // Fireflies 30-day creation window honesty check (never "Meetings in last 30 days")
  await expect(firefliesCard).toContainText('Records created in last 30 days');
  await expect(firefliesCard).toContainText(
    'Covers transcripts created in the last 30 days, not meetings held in them',
  );

  // Check reconnectRequired state explicitly
  await openHarness(page, '?activated=true&granolaState=reconnectRequired');
  const reconnectCard = page.locator('article[data-provider="granola"]');
  await expect(reconnectCard).toContainText('Granola requires reconnection');
  await expect(
    reconnectCard.getByRole('button', { name: 'Reconnect Granola' }),
  ).toBeVisible();
});

test('dated searchable library deduplicates components, keeps Fireflies creation date separate from meetingDate, and enforces unavailable ineligibility', async ({
  page,
}) => {
  await openHarness(page, '?activated=true');

  const list = page.getByRole('list', { name: 'Canonical imported meetings' });
  await expect(list.getByRole('listitem')).toHaveCount(4);

  // Unchecking "Include unknown meeting dates" hides both Fireflies records
  // even though they have providerCreatedAtMs in November 2026!
  await page
    .getByRole('checkbox', { name: /Include unknown meeting dates/i })
    .uncheck();
  await expect(list.getByRole('listitem')).toHaveCount(2);
  await expect(page.getByText('Showing 2 of 4 meetings.')).toBeVisible();

  // Re-check unknown dates and inspect Fireflies structured JSON decoding
  await page
    .getByRole('checkbox', { name: /Include unknown meeting dates/i })
    .check();
  await list
    .getByRole('button', { name: /Solstice Observatory hardware review/i })
    .click();

  const detail = page.getByRole('article', {
    name: 'Details for Solstice Observatory hardware review',
  });
  await expect(detail).toContainText('Unknown meeting date (timezone unknown)');
  await expect(detail).toContainText('2026-11-21 09:42 UTC');
  // Decoded structured Fireflies transcript sentences (never raw unvalidated JSON blob)
  await expect(detail).toContainText(
    '[3:14] Jordan: The dome sensor harness ships from Portland on Tuesday.',
  );

  // Unavailable/withdrawn Fireflies record stays visible locally but disables Prior context & regeneration
  await list
    .getByRole('button', { name: /Linden Creek contract scope/i })
    .click();
  const unavailableDetail = page.getByRole('article', {
    name: 'Details for Linden Creek contract scope',
  });
  await expect(
    unavailableDetail.getByRole('button', {
      name: 'Add to session Prior context',
    }),
  ).toBeDisabled();
  await expect(unavailableDetail).toContainText(
    'withheld from Prior context and cues',
  );
  await expect(unavailableDetail).toContainText(
    'Previously imported component bytes were preserved after an omitted or empty/placeholder provider response; not freshly confirmed.',
  );
  await expect(unavailableDetail).not.toContainText(
    'retainedComponentsNotConfirmed',
  );
  // Aged-out rolling-window entry preserves its older per-entry fetchedAtMs
  // separately from the newer provider scan timestamp
  await expect(unavailableDetail).toContainText(
    'Last observed (this record) 2026-11-10 12:00 UTC — not refreshed or confirmed by latest provider scan (2026-11-28 18:14 UTC)',
  );
});

test('editable local summary guards dual-revision conflicts, supports revert, and refuses regeneration when transcript is missing', async ({
  page,
}) => {
  // 1. Conflict path: editing while revision moved rejects save without losing draft
  await openHarness(page, '?activated=true&simulateConflict=true');
  const harborDetail = page.getByRole('article', {
    name: 'Details for Northwind Harbor Q4 launch sync',
  });
  await expect(harborDetail).toContainText(
    'Newer provider summary arrived on sync — your local edit was kept',
  );
  await harborDetail
    .getByRole('button', { name: 'Edit local summary' })
    .click();
  const textarea = harborDetail.getByLabel(
    'Local summary text (stored on this computer only)',
  );
  await textarea.fill('Updated local summary before conflict check.');
  await harborDetail
    .getByRole('button', { name: 'Save local summary' })
    .click();

  await expect(harborDetail.getByRole('alert')).toContainText(
    'changed before your save completed',
  );
  // Draft stays editable after conflict so user never loses text
  await expect(textarea).toHaveValue(
    'Updated local summary before conflict check.',
  );

  // 2. Retrying save succeeds, bumps localSummaryRevision (2 -> 3), preserves provider original
  await harborDetail
    .getByRole('button', { name: 'Save local summary' })
    .click();
  await expect(
    page.getByText(/Saved local summary \(local rev 3\)/i),
  ).toBeVisible();
  await expect(harborDetail).toContainText(
    'Provider original summary (preserved · source rev 3)',
  );

  // 3. Revert clears local overlay and increments localSummaryRevision (3 -> 4)
  await harborDetail
    .getByRole('button', { name: 'Revert to provider original' })
    .click();
  await expect(
    page.getByText(/Reverted to provider original summary \(local rev 4\)/i),
  ).toBeVisible();

  // 4. Missing/plan-limited transcript explicitly refuses transcript-grounded regeneration
  const list = page.getByRole('list', { name: 'Canonical imported meetings' });
  await list
    .getByRole('button', { name: /Cedar Mill vendor onboarding/i })
    .click();
  const cedarDetail = page.getByRole('article', {
    name: 'Details for Cedar Mill vendor onboarding',
  });
  await expect(cedarDetail).toContainText(
    'Transcript-grounded regeneration unavailable',
  );
  await expect(cedarDetail).toContainText(
    'TalkQTE never regenerates a summary from a summary alone.',
  );
});

test('passes WCAG 2.1/2.2 AA accessibility audit and has zero horizontal overflow at 1280px and 390px', async ({
  page,
}) => {
  await openHarness(page, '?activated=true');

  // Desktop check
  await page.setViewportSize({ width: 1280, height: 900 });
  const desktopOverflow = await page.evaluate(
    () =>
      document.documentElement.scrollWidth -
      document.documentElement.clientWidth,
  );
  expect(desktopOverflow).toBe(0);
  expect(await axeViolations(page)).toEqual([]);

  // Narrow 390px check
  await page.setViewportSize({ width: 390, height: 844 });
  const narrowOverflow = await page.evaluate(
    () =>
      document.documentElement.scrollWidth -
      document.documentElement.clientWidth,
  );
  expect(narrowOverflow).toBe(0);
  expect(await axeViolations(page)).toEqual([]);
});

test('isolates same sourceId across different accounts and workspaces for selection, summary edits, and deletion', async ({
  page,
}) => {
  await openHarness(page, '?activated=true&duplicateSourceId=true');

  const list = page.getByRole('list', { name: 'Canonical imported meetings' });
  await expect(list.getByRole('listitem')).toHaveCount(5);

  const harborBtn = list.getByRole('button', {
    name: /Northwind Harbor Q4 launch sync.*Granola · Harbor Studio/i,
  });
  const beaconBtn = list.getByRole('button', {
    name: /Northwind Harbor Q4 launch sync \(Beacon Ops copy\).*Granola · Beacon Ops/i,
  });
  await expect(harborBtn).toBeVisible();
  await expect(beaconBtn).toBeVisible();

  // Edit local summary in Harbor Studio and verify Beacon Ops (same sourceId) is unchanged
  await harborBtn.click();
  const harborDetail = page.getByRole('article', {
    name: 'Details for Northwind Harbor Q4 launch sync',
  });
  await harborDetail
    .getByRole('button', { name: 'Edit local summary' })
    .click();
  await harborDetail
    .getByLabel('Local summary text (stored on this computer only)')
    .fill('Harbor Studio isolated local summary update.');
  await harborDetail
    .getByRole('button', { name: 'Save local summary' })
    .click();
  await expect(harborDetail).toContainText(
    'Harbor Studio isolated local summary update.',
  );

  await beaconBtn.click();
  const beaconDetail = page.getByRole('article', {
    name: 'Details for Northwind Harbor Q4 launch sync (Beacon Ops copy)',
  });
  await expect(beaconDetail).toContainText(
    'Beacon Ops independent summary for the same source ID in a separate account and workspace.',
  );
  await expect(beaconDetail).not.toContainText(
    'Harbor Studio isolated local summary update.',
  );

  // Delete Harbor Studio copy and verify Beacon Ops copy remains intact
  await harborBtn.click();
  await harborDetail
    .getByRole('button', { name: 'Delete local copy…' })
    .click();
  await harborDetail
    .getByRole('button', { name: 'Delete local copy', exact: true })
    .click();

  await expect(list.getByRole('listitem')).toHaveCount(4);
  await expect(beaconBtn).toBeVisible();
  await expect(harborBtn).toHaveCount(0);
});

test('retains persisted provider retry deadline visibly after pausing or disconnecting', async ({
  page,
}) => {
  await openHarness(page, '?activated=true');
  const firefliesCard = page.locator('article[data-provider="fireflies"]');

  // Starts in backoff with nextAttemptAtMs 2026-11-30 00:00 UTC
  await expect(firefliesCard).toContainText('2026-11-30 00:00 UTC');

  // Pausing sync keeps the persisted retry deadline visible
  await firefliesCard.getByRole('button', { name: 'Pause sync' }).click();
  await expect(firefliesCard).toHaveAttribute('data-sync-state', 'paused');
  await expect(firefliesCard).toContainText(
    'Persisted provider retry deadline retained',
  );
  await expect(firefliesCard).toContainText('2026-11-30 00:00 UTC');
});

test('maps PR503 Fireflies 7-command host DTO honestly with restart-paused key state and visibly unavailable unbuilt controls', async ({
  page,
}) => {
  await openHarness(page, '?activated=true&firefliesHostSlice=true');

  const firefliesCard = page.locator('article[data-provider="fireflies"]');
  await expect(firefliesCard).toContainText(
    'Paused after restart. Reconnect to resume.',
  );
  await expect(firefliesCard).toContainText(
    'Persisted provider retry deadline retained',
  );
  await expect(firefliesCard).toContainText('2026-11-30 00:00 UTC');
  await expect(firefliesCard).toContainText(
    'What you can do with imported meetings',
  );
  // Delete local archive is visibly unavailable in bounded 7-command slice
  await expect(
    firefliesCard.getByRole('button', {
      name: 'Delete local Fireflies archive (not available yet)',
    }),
  ).toBeDisabled();

  // Metadata-only library listing keeps body/edit/delete/select visibly unavailable
  // while still showing stored component kinds and local summary revision
  const detail = page.getByRole('article', {
    name: 'Details for Solstice Harbor metadata-only record',
  });
  await expect(detail).toContainText(
    'Meeting details only; the full text, editing and deleting are not available yet',
  );
  await expect(detail).toContainText(
    'transcriptJson, summaryJson, speakersJson',
  );
  await expect(
    detail.getByRole('button', {
      name: 'Edit local summary (not available yet)',
    }),
  ).toBeDisabled();
  await expect(
    detail.getByRole('button', {
      name: 'Delete local copy (not available yet)',
    }),
  ).toBeDisabled();
  await expect(
    detail.getByRole('button', { name: 'Add to session Prior context' }),
  ).toBeDisabled();
  // Never falsely claims transcript is missing when transcriptJson is in metadataComponentKinds
  await expect(detail).not.toContainText(
    'No full transcript is stored for this meeting',
  );
});
