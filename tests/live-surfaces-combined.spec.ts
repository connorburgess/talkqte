// Combined live-session UI surfaces: Turn Timer, Session Glossary, Live Ask
// (Show source + prepared Send), Live List topic citations, Notes, and Cue slot
// working together across desktop, mid, narrow, and compact viewports.
// Fictional greenhouse fixture only; no microphone, provider, or network calls.
import { expect, test } from '@playwright/test';
import AxeBuilder from '@axe-core/playwright';
import { openLiveTranscript } from './fixtures/live-transcript';
import type {} from './fixtures/native-meeting-qa';
import type { ListItem, LiveList, Segment } from '../src/lib/types';

const lines: Segment[] = [
  {
    id: 'l-1',
    atMs: 15_000,
    speaker: 'Alex',
    speakerId: 0,
    text: 'Can we confirm the FOH lighting schedule before Thursday?',
  },
  {
    id: 'l-2',
    atMs: 45_000,
    speaker: 'You',
    text: 'Yes, the bench bookings and FOH rig check are both set for Wednesday.',
  },
  {
    id: 'l-3',
    atMs: 90_000,
    speaker: 'Alex',
    speakerId: 0,
    text: 'Great, let us keep the volunteer checklist short for the weekend.',
  },
];

const liveList: LiveList = {
  phase: 'updated',
  updatedAtMs: 85_000,
  sections: ['topic'],
  items: [
    {
      id: 'T1',
      section: 'topic',
      text: 'FOH lighting schedule',
      state: 'open',
      current: false,
      addedAtMs: 15_000,
      changedAtMs: 15_000,
      citations: [{ id: 'l-1', atMs: 15_000, text: lines[0].text }],
    } as ListItem,
    {
      id: 'T2',
      section: 'topic',
      text: 'Bench bookings and weekend volunteer checklist',
      state: 'open',
      current: true,
      addedAtMs: 45_000,
      changedAtMs: 90_000,
      citations: [{ id: 'l-2', atMs: 45_000, text: lines[1].text }],
    } as ListItem,
  ],
};

const cue = {
  id: 'live:combined-1',
  kind: 'Owner',
  question: 'Who is confirming the Wednesday rig check?',
  evidence: lines[1].text,
  sourceId: lines[1].id,
  remainingMs: 18_000,
  totalMs: 18_000,
  held: false,
  resolvedBy: null,
  note: null,
  aboutFocus: false,
};

const viewports = [
  { name: 'desktop', width: 1320, height: 840 },
  { name: 'mid', width: 800, height: 660 },
  { name: 'narrow', width: 390, height: 844 },
  { name: 'compact', width: 320, height: 660 },
];

for (const vp of viewports) {
  test(`combined live-session surfaces stay accessible and uncrowded at ${vp.name} (${vp.width}x${vp.height})`, async ({
    page,
  }) => {
    await openLiveTranscript(
      page,
      vp.width,
      '/?live&processor&hosted&keys=set',
    );
    await page.setViewportSize({ width: vp.width, height: vp.height });
    await page.evaluate(
      ({ transcript, list, nextCue }) => {
        window.liveTest.publish({
          meetingTitle: 'Fictional Greenhouse Planning',
          transcript,
          elapsedMs: 740_000,
          liveList: list,
        });
        window.liveTest.setCue(nextCue);
      },
      { transcript: lines, list: liveList, nextCue: cue },
    );

    // Start turn timer and advance 90s
    await page.getByRole('button', { name: 'Start turn', exact: true }).click();
    await page.evaluate(() => window.liveTest.publish({ elapsedMs: 830_000 }));
    await expect(
      page.getByRole('timer', { name: 'Elapsed turn time' }),
    ).toHaveText('Turn 1:30');

    // Open Glossary, add a term, verify duplicate alert & touch targets, close via Escape
    const glossaryTrigger = page.getByRole('button', {
      name: 'Glossary',
      exact: true,
    });
    await glossaryTrigger.click();
    const glossaryDialog = page.getByRole('dialog', { name: 'Glossary' });
    await glossaryDialog.getByLabel('Term', { exact: true }).fill('FOH');
    await glossaryDialog
      .getByLabel('Definition', { exact: true })
      .fill('Front of house lighting and audio desk.');
    await glossaryDialog.getByRole('button', { name: 'Add term' }).click();
    await glossaryDialog.getByLabel('Term', { exact: true }).fill('foh');
    await expect(glossaryDialog.getByRole('alert')).toBeVisible();

    if (vp.width <= 520) {
      for (const name of ['Close', 'Edit FOH', 'Remove FOH']) {
        const box = await glossaryDialog
          .getByRole('button', { name, exact: true })
          .boundingBox();
        expect(box?.height ?? 0).toBeGreaterThanOrEqual(44);
      }
    }

    const glossaryAxe = await new AxeBuilder({ page }).analyze();
    expect(glossaryAxe.violations).toEqual([]);

    await page.keyboard.press('Escape');
    await expect(glossaryDialog).toHaveCount(0);
    await expect(glossaryTrigger).toBeFocused();

    // Mark a transcript line so Marks (1), Glossary, and Last two minutes share .live-find
    await page.getByRole('button', { name: /Mark line at 0:15/i }).click();
    expect(
      await page.evaluate(
        () => document.documentElement.scrollWidth <= window.innerWidth,
      ),
    ).toBe(true);

    const transcriptAxe = await new AxeBuilder({ page }).analyze();
    expect(transcriptAxe.violations).toEqual([]);

    // Open My definitions from matching line and return focus on Escape
    const lineDefBtn = page
      .locator('#transcript-line-l-1')
      .getByRole('button', { name: 'My definitions at 0:15' });
    await lineDefBtn.click();
    const defsDialog = page.getByRole('dialog', { name: 'My definitions' });
    await expect(defsDialog).toContainText(
      'Front of house lighting and audio desk.',
    );
    await page.keyboard.press('Escape');
    await expect(defsDialog).toHaveCount(0);
    await expect(lineDefBtn).toBeFocused();

    // Jump from Live List topic citation to transcript line
    await page
      .getByRole('button', {
        name: 'Show source for FOH lighting schedule at 0:15',
      })
      .click();
    await expect(page.locator('#transcript-line-l-1')).toBeFocused();

    // Switch to Ask tab, send a question with 2 citations, expand Show source
    await page.getByRole('tab', { name: 'Ask', exact: true }).click();
    await page.evaluate(() => {
      window.qaTest.answer({
        answer:
          'Wednesday was confirmed for both the bench bookings and the FOH rig check.',
        citations: ['l-2', 'l-1'],
        insufficient: false,
      });
    });
    const askPanel = page.locator('#ask-panel');
    await askPanel
      .getByRole('textbox', { name: 'Your question' })
      .fill('What was confirmed for Wednesday?');
    await askPanel.getByRole('button', { name: 'Send', exact: true }).click();

    const showSource = askPanel
      .getByRole('button', { name: /Show source 0:45/i })
      .first();
    await expect(showSource).toBeVisible();
    await showSource.click();
    const quote = askPanel.locator('.ask-source blockquote');
    await expect(quote).toContainText(lines[1].text);

    // Trigger prepared Send timing hint with a newer line
    await page.evaluate(() =>
      window.liveTest.say('Bring spare batteries for the wireless handsets.'),
    );
    await expect(askPanel).toContainText('Newer lines are excluded.');

    if (vp.width <= 520) {
      for (const name of [
        'View transcript',
        'Use latest transcript',
        'Clear conversation',
        'Hide source 0:45',
        'Transcript 0:45',
      ]) {
        const box = await askPanel
          .getByRole('button', { name, exact: true })
          .boundingBox();
        expect(box?.height ?? 0).toBeGreaterThanOrEqual(44);
      }
    }

    expect(
      await page.evaluate(
        () => document.documentElement.scrollWidth <= window.innerWidth,
      ),
    ).toBe(true);
    const askAxe = await new AxeBuilder({ page }).analyze();
    expect(askAxe.violations).toEqual([]);

    // Switch to Notes tab and verify no overflow
    await page.getByRole('tab', { name: 'Notes', exact: true }).click();
    await expect(page.locator('#meeting-notes')).toBeVisible();
    expect(
      await page.evaluate(
        () => document.documentElement.scrollWidth <= window.innerWidth,
      ),
    ).toBe(true);
  });
}
