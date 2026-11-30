// User-facing clarity, disclosure, and narrow/dock layout regressions for
// Prior context, Cue cards, and Dock prepared-notes peek. Fictional fixtures
// only; native macOS focus, VoiceOver, and real provider calls remain separate.
import { expect, test, type Page } from '@playwright/test';
import type {} from './fixtures/native-microphone';
import type {} from './fixtures/native-granola';
import type {} from './fixtures/native-prior-context';
import type { Cue, DockPreparedNotes } from '../src/lib/types';

test.use({ timezoneId: 'UTC', locale: 'en-GB' });

async function routeFixture(page: Page, fixturePath: string) {
  await page.emulateMedia({ reducedMotion: 'reduce' });
  await page.route('**/*', async (route) => {
    if (route.request().resourceType() !== 'document') return route.continue();
    const response = await route.fetch();
    await route.fulfill({
      response,
      body: (await response.text()).replace('/src/main.tsx', fixturePath),
    });
  });
}

test('prior context collapses static policy/update-scope copy into keyboard disclosures and renders freshness in sentence case below excerpts', async ({
  page,
}) => {
  await page.setViewportSize({ width: 390, height: 844 });
  await routeFixture(page, '/tests/fixtures/native-microphone.ts');
  await page.goto('/?granola&update-check&keys=set');

  const panel = page.getByRole('region', { name: 'Prior context' });
  await panel.locator('.context-disclosure > summary').press('Enter');

  // Privacy & source details starts collapsed and expands via keyboard.
  const infoToggle = panel.getByRole('button', {
    name: 'Privacy & source details',
    exact: true,
  });
  await expect(infoToggle).toHaveAttribute('aria-expanded', 'false');
  await expect(panel.locator('.context-info-body')).toBeHidden();
  const infoToggleBox = (await infoToggle.boundingBox())!;
  expect(infoToggleBox.height).toBeGreaterThanOrEqual(44);
  await infoToggle.press('Enter');
  await expect(infoToggle).toHaveAttribute('aria-expanded', 'true');
  await expect(panel.locator('.context-info-body')).toBeVisible();
  await expect(panel.locator('.context-info-body')).toContainText(
    'excluded from Markdown exports',
  );
  await infoToggle.press('Enter');
  await expect(infoToggle).toHaveAttribute('aria-expanded', 'false');

  // Connect Granola, import two notes, and run an explicit update check.
  await panel
    .getByRole('button', { name: 'Connect Granola', exact: true })
    .click();
  await panel
    .getByRole('button', { name: 'Choose Granola notes', exact: true })
    .click();
  const chooser = page.getByRole('dialog', { name: /Choose notes/ });
  await chooser.getByRole('checkbox').nth(0).check();
  await chooser.getByRole('checkbox').nth(1).check();
  await chooser.getByRole('button', { name: 'Import 2 selected' }).click();

  const sendToggle = panel.getByRole('button', {
    name: 'What this sends',
    exact: true,
  });
  await expect(sendToggle).toHaveAttribute('aria-expanded', 'false');
  await expect(panel.locator('.context-inline-copy')).toBeHidden();
  const sendToggleBox = (await sendToggle.boundingBox())!;
  expect(sendToggleBox.height).toBeGreaterThanOrEqual(44);
  await sendToggle.press('Enter');
  await expect(sendToggle).toHaveAttribute('aria-expanded', 'true');
  await expect(panel.locator('.context-inline-copy')).toBeVisible();
  await expect(panel.locator('.context-inline-copy')).toContainText(
    'Only their identifiers are sent',
  );
  await sendToggle.press('Enter');

  await page.evaluate(() =>
    window.granolaTest.setProvider({
      changed: ['garden-0'],
      missing: ['garden-1'],
    }),
  );
  await panel
    .getByRole('button', { name: 'Check for updates', exact: true })
    .click();

  const unverifiedItem = panel.getByRole('listitem').nth(1);
  const excerpt = unverifiedItem.locator('.context-item-excerpt');
  const freshness = unverifiedItem.locator('.context-freshness');
  await expect(excerpt).toBeVisible();
  await expect(freshness).toBeVisible();

  // Note excerpt sits above freshness status and freshness uses readable sentence case.
  const excerptBox = (await excerpt.boundingBox())!;
  const freshnessBox = (await freshness.boundingBox())!;
  expect(excerptBox.y).toBeLessThan(freshnessBox.y);
  const freshnessStyle = await freshness.evaluate((el) => {
    const s = getComputedStyle(el);
    return { textTransform: s.textTransform, fontSize: parseFloat(s.fontSize) };
  });
  expect(freshnessStyle.textTransform).toBe('none');
  expect(freshnessStyle.fontSize).toBeGreaterThanOrEqual(12);

  // Zero horizontal overflow at 390px narrow.
  const overflow = await page.evaluate(
    () => document.documentElement.scrollWidth > window.innerWidth,
  );
  expect(overflow).toBe(false);
});

test('archived and unavailable prior-context states keep clear recovery actions with 44px narrow targets and no duplicate essay', async ({
  page,
}) => {
  await page.setViewportSize({ width: 390, height: 844 });
  await routeFixture(page, '/tests/fixtures/native-prior-context.tsx');
  await page.goto('/?case=unavailable');

  const panel = page.getByRole('region', { name: 'Prior context' });
  await panel.locator('.context-disclosure > summary').press('Enter');

  await expect(panel.locator('.context-availability')).toBeVisible();
  await expect(panel).toContainText('Saved meeting context is unavailable.');
  const reviewButton = panel.getByRole('button', {
    name: 'Review saved meetings',
  });
  await expect(reviewButton).toBeVisible();
  const reviewBox = (await reviewButton.boundingBox())!;
  expect(reviewBox.height).toBeGreaterThanOrEqual(44);

  // Static policy prose stays tucked inside the collapsed details disclosure.
  const infoToggle = panel.getByRole('button', {
    name: 'Privacy & source details',
    exact: true,
  });
  await expect(infoToggle).toHaveAttribute('aria-expanded', 'false');
  await expect(panel.locator('.context-info-body')).toBeHidden();
});

test('dock cue card keeps short quotes crisp with a compact edge fade and dock notes peek fits header on one row without primary rev metadata', async ({
  page,
}) => {
  await page.setViewportSize({ width: 320, height: 232 });
  await routeFixture(page, '/tests/fixtures/native-microphone.ts');
  await page.goto('/?window=cue&live');
  await page.waitForFunction(() => !!window.liveTest);
  await page.evaluate(() => window.liveTest.start());

  const cue: Cue = {
    id: 'clarity-dock-cue',
    kind: 'Suggestion',
    question:
      'Will the draft be ready Wednesday so legal has two days before Friday?',
    evidence: 'Can we commit to shipping the rollout checklist by Friday?',
    sourceId: 'transcript:1',
    remainingMs: 14_000,
    totalMs: 18_000,
    held: false,
    resolvedBy: null,
    note: null,
    aboutFocus: false,
    sources: [
      {
        id: 'transcript:1',
        revision: 1,
        text: 'Can we commit to shipping the rollout checklist by Friday?',
        provenance: { kind: 'transcript', atMs: 62_000, speaker: 'Maya' },
      },
    ],
  };

  const prepared: DockPreparedNotes = {
    sessionMode: 'interview',
    focus: ['Queue trade-off', 'Migration rollback'],
    notes: 'Fictional example: moved batch billing to a bounded worker queue.',
    priorNotes: [
      {
        provider: 'granola',
        sourceId: 'g-1',
        title: 'Billing queue retro',
        sourceDate: '2026-11-04',
        excerpt: 'Dry-run replay cap prevented duplicate invoices.',
        revision: 3,
      },
      {
        provider: 'file',
        sourceId: 'f-1',
        title: 'Cutover runbook',
        sourceDate: '',
        excerpt: 'Keep manual replay confirmation enabled.',
        revision: 1,
        unconfirmed: true,
      },
    ],
  };

  await page.evaluate(
    async ({ c, p }) => {
      await window.liveTest.setCue(c);
      await window.liveTest.setPreparedNotes(p);
    },
    { c: cue, p: prepared },
  );

  // Cue card edge fade stays compact (<= 24px) so short quotes stay readable.
  const question = page.getByRole('region', { name: 'Suggested question' });
  await expect(question).toBeVisible();
  const fadeHeight = await question.evaluate((el) =>
    parseFloat(getComputedStyle(el, '::after').height),
  );
  expect(fadeHeight).toBeLessThanOrEqual(24);
  await expect(question.locator('.cue-quote')).toBeVisible();

  // Open DockNotesPeek: single-row compact header, clean provenance without rev N.
  await page
    .getByRole('button', { name: 'Prepared notes', exact: true })
    .click();
  const peek = page.getByRole('region', {
    name: 'Prepared notes',
    exact: true,
  });
  await expect(peek).toBeVisible();

  const headBox = (await peek.locator('.dock-notes-peek-head').boundingBox())!;
  expect(headBox.height).toBeLessThanOrEqual(52);

  const priorList = peek.getByRole('list', { name: 'Prior notes' });
  await expect(priorList).toContainText('Granola · 2026-11-04');
  await expect(priorList).toContainText('File · Unknown date');
  await expect(priorList).toContainText('Not verified');
  await expect(priorList).not.toContainText('rev 3');
  await expect(priorList).not.toContainText('rev 1');

  // Revision and read-only scope stay keyboard-accessible inside Details.
  const details = peek.locator('details.dock-notes-peek-details');
  await expect(details).not.toHaveAttribute('open', '');
  await details.locator('summary').press('Enter');
  await expect(details).toHaveAttribute('open', '');
  await expect(details).toContainText('Billing queue retro · rev 3');
  await expect(details).toContainText('Cutover runbook · rev 1');
  await expect(details).toContainText(
    'Viewing does not share notes with providers or grant processing.',
  );
});
