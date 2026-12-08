import { expect, test, type Page } from '@playwright/test';
import {
  interleaveTranscriptCues,
  partitionCuesByGaps,
  type InlineTranscriptCue,
} from '../src/lib/transcriptCues';
import { groupTranscriptTurns } from '../src/lib/transcriptTurns';
import type {} from './fixtures/native-microphone';
import type {} from './fixtures/native-meeting-history';

async function openNative(page: Page) {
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
  await page.goto('/?keys=set');
}

test('interleaveTranscriptCues places cues after the last cited transcript line', () => {
  const turns = groupTranscriptTurns([
    { id: 'l-1', atMs: 5_000, speaker: 'Priya', text: 'First fictional line.' },
    {
      id: 'l-2',
      atMs: 8_000,
      speaker: 'Priya',
      text: 'Second fictional line.',
    },
    { id: 'l-3', atMs: 15_000, speaker: 'You', text: 'Third fictional line.' },
    {
      id: 'l-4',
      atMs: 25_000,
      speaker: 'Priya',
      text: 'Fourth fictional line.',
    },
  ]);

  const cues: InlineTranscriptCue[] = [
    {
      atMs: 30_000,
      kind: 'You could ask',
      question: 'Cited earlier turn despite later timestamp.',
      citedLineIds: ['l-1', 'l-2'],
    },
    {
      atMs: 9_000,
      kind: 'Asked you',
      question: 'Cited across turns lands after the last cited turn.',
      sources: [
        { id: 'l-1', provenance: { kind: 'transcript' } },
        { id: 'l-3', provenance: { kind: 'transcript' } },
        { id: 'note-9', provenance: { kind: 'priorNote' } },
      ],
    },
    {
      atMs: 10_000,
      kind: 'You could ask',
      question: 'Single sourceId match.',
      sourceId: 'l-4',
    },
  ];

  const entries = interleaveTranscriptCues(turns, cues);
  const summary = entries.map((e) =>
    e.kind === 'item' ? `turn:${e.item.id}` : `cue:${e.cueIndex}`,
  );
  expect(summary).toEqual([
    'turn:l-1',
    'cue:0',
    'turn:l-3',
    'cue:1',
    'turn:l-4',
    'cue:2',
  ]);
});

test('interleaveTranscriptCues falls back to atMs/createdAtMs order and places missing timestamps at the end', () => {
  const lines = [
    { id: 'a', atMs: 10_000 },
    { id: 'b', atMs: 20_000 },
    { id: 'c', atMs: 35_000 },
  ];

  const cues: InlineTranscriptCue[] = [
    {
      question: 'No timestamp at all.',
    },
    {
      atMs: 5_000,
      question: 'Before first line.',
    },
    {
      createdAtMs: 22_000,
      question: 'Uses createdAtMs after line b.',
    },
    {
      atMs: 10_000,
      question: 'Exact match with line a lands after line a.',
    },
    {
      atMs: Number.NaN,
      question: 'Non-finite timestamp falls back to end.',
    },
    {
      atMs: 40_000,
      question: 'After last line.',
    },
  ];

  const entries = interleaveTranscriptCues(lines, cues);
  const summary = entries.map((e) =>
    e.kind === 'item' ? `line:${e.item.id}` : `cue:${e.cue.question}`,
  );
  expect(summary).toEqual([
    'cue:Before first line.',
    'line:a',
    'cue:Exact match with line a lands after line a.',
    'line:b',
    'cue:Uses createdAtMs after line b.',
    'line:c',
    'cue:After last line.',
    'cue:No timestamp at all.',
    'cue:Non-finite timestamp falls back to end.',
  ]);
});

test('partitionCuesByGaps distributes cues across resumed-meeting gaps cleanly', () => {
  const cues: InlineTranscriptCue[] = [
    { atMs: 5_000, question: 'Part 0 cue' },
    { atMs: 65_000, question: 'Part 1 cue' },
    { question: 'Missing timestamp cue' },
  ];
  const buckets = partitionCuesByGaps(cues, [{ atMs: 60_000 }]);
  expect(buckets.map((b) => b.map((x) => x.cue.question))).toEqual([
    ['Part 0 cue'],
    ['Part 1 cue', 'Missing timestamp cue'],
  ]);
});

test('Saved Meeting shows inline cues on by default, toggles visibility, and hides toggle when 0 cues', async ({
  page,
}) => {
  await page.addInitScript(() => {
    const win = window as typeof window & { standInMeetings?: unknown[] };
    win.standInMeetings = [
      {
        title: 'Fictional orchard pump review',
        startedAtMs: Date.UTC(2026, 4, 12, 14, 0),
        durationMs: 90_000,
        sources: 'both',
        notes: 'Check Friday gauge delivery.',
        transcript: [
          {
            atMs: 5_000,
            label: 'them',
            speakerId: 0,
            text: 'We can switch the fictional north pump on Friday.',
          },
          {
            atMs: 18_000,
            label: 'you',
            text: 'I will check with Sam before standup.',
          },
          {
            atMs: 32_000,
            label: 'them',
            speakerId: 0,
            text: 'Let us keep the backup valve closed until Monday.',
          },
        ],
        cues: [
          {
            atMs: 9_000,
            kind: 'You could ask',
            question: 'Who signs off if the gauge arrives after noon?',
            evidence: 'We can switch the fictional north pump on Friday.',
          },
          {
            atMs: 36_000,
            kind: 'Asked you',
            question: 'Confirm whether Monday maintenance is booked.',
            evidence: 'Let us keep the backup valve closed until Monday.',
          },
        ],
      },
      {
        title: 'Fictional quiet check-in',
        startedAtMs: Date.UTC(2026, 4, 13, 10, 0),
        durationMs: 30_000,
        sources: 'microphone',
        notes: '',
        transcript: [
          {
            atMs: 4_000,
            label: 'you',
            text: 'Everything in the fictional potting shed is stocked.',
          },
        ],
        cues: [],
      },
    ];
  });

  await openNative(page);
  await page.getByRole('button', { name: 'Meetings', exact: true }).click();
  await page
    .getByRole('button', { name: /^Fictional orchard pump review/ })
    .click();

  const region = page.getByRole('region', { name: /Transcript \(3\)/ });
  const toggle = region.getByRole('button', { name: 'Show cues (2)' });
  await expect(toggle).toBeVisible();
  await expect(toggle).toHaveAttribute('aria-pressed', 'true');

  // Inline cues appear in the right positions between turns.
  const ordered = region.locator(
    '.transcript > .transcript-segment, .transcript > .transcript-inline-cue',
  );
  await expect(ordered).toHaveCount(5);
  await expect(ordered.nth(0)).toContainText(
    'We can switch the fictional north pump on Friday.',
  );
  await expect(ordered.nth(1)).toHaveClass(/transcript-inline-cue/);
  await expect(ordered.nth(1)).not.toHaveClass(/\bis-asked\b/);
  await expect(ordered.nth(1)).toContainText('Cue');
  await expect(ordered.nth(1)).toContainText('0:09');
  await expect(ordered.nth(1)).toContainText(
    'Who signs off if the gauge arrives after noon?',
  );
  await expect(ordered.nth(2)).toContainText(
    'I will check with Sam before standup.',
  );
  await expect(ordered.nth(3)).toContainText(
    'Let us keep the backup valve closed until Monday.',
  );
  await expect(ordered.nth(4)).toHaveClass(/transcript-inline-cue/);
  await expect(ordered.nth(4)).toHaveClass(/\bis-asked\b/);
  await expect(ordered.nth(4)).toContainText('0:36');
  await expect(ordered.nth(4)).toContainText(
    'Confirm whether Monday maintenance is booked.',
  );

  // Speaker rename still works with inline cues present.
  await region
    .getByRole('button', { name: 'Rename Speaker 1' })
    .first()
    .click();
  const speakerInput = region.getByRole('textbox', { name: 'Speaker 1 name' });
  await speakerInput.fill('Priya');
  await speakerInput.press('Enter');
  await expect(region.locator('.transcript-speaker-chip')).toHaveText([
    'Priya',
    'Priya',
  ]);

  // Toggle hides inline cues; clicking again shows them.
  await toggle.click();
  await expect(toggle).toHaveAttribute('aria-pressed', 'false');
  await expect(region.locator('.transcript-inline-cue')).toHaveCount(0);
  await expect(region.locator('.transcript-segment')).toHaveCount(3);

  await toggle.click();
  await expect(toggle).toHaveAttribute('aria-pressed', 'true');
  await expect(region.locator('.transcript-inline-cue')).toHaveCount(2);

  // Keyboard activation toggles visibility cleanly.
  await toggle.focus();
  await page.keyboard.press('Enter');
  await expect(toggle).toHaveAttribute('aria-pressed', 'false');
  await expect(region.locator('.transcript-inline-cue')).toHaveCount(0);
  await page.keyboard.press('Space');
  await expect(toggle).toHaveAttribute('aria-pressed', 'true');
  await expect(region.locator('.transcript-inline-cue')).toHaveCount(2);

  // Meeting with 0 cues hides the toggle completely.
  await page.getByRole('button', { name: 'Back to meetings' }).click();
  await page.getByRole('button', { name: /^Fictional quiet check-in/ }).click();
  const quietRegion = page.getByRole('region', { name: /Transcript \(1\)/ });
  await expect(
    quietRegion.getByRole('button', { name: /Show cues/ }),
  ).toHaveCount(0);
  await expect(quietRegion.locator('.transcript-inline-cue')).toHaveCount(0);
});

test('Notebook transcript shows inline cues toggle when cues exist and hides it when 0 cues', async ({
  page,
}) => {
  await openNative(page);
  await page.evaluate(() => {
    window.liveTest.start();
    window.liveTest.publish({
      transcript: [
        {
          id: 'n-1',
          atMs: 6_000,
          speaker: 'Speaker 1',
          speakerId: 0,
          text: 'The fictional seed catalog closes on Thursday.',
        },
        {
          id: 'n-2',
          atMs: 22_000,
          speaker: 'You',
          text: 'We can finalize the counts right after this call.',
        },
      ],
      shownCues: [],
    });
  });

  await page.getByRole('tab', { name: /Transcript/ }).click();
  const panel = page.locator('#transcript-panel');
  await expect(panel.getByRole('button', { name: /Show cues/ })).toHaveCount(0);
  await expect(panel.locator('.transcript-inline-cue')).toHaveCount(0);

  // Publish shown cues into the active session.
  await page.evaluate(() => {
    window.liveTest.publish({
      shownCues: [
        {
          atMs: 8_000,
          kind: 'You could ask',
          question: 'Which seed varieties still need approval?',
          evidence: 'The fictional seed catalog closes on Thursday.',
        },
      ],
    });
  });

  const toggle = panel.getByRole('button', { name: 'Show cues (1)' });
  await expect(toggle).toBeVisible();
  await expect(toggle).toHaveAttribute('aria-pressed', 'true');

  const ordered = panel.locator(
    '> .transcript-segment, > .transcript-inline-cue',
  );
  await expect(ordered).toHaveCount(3);
  await expect(ordered.nth(0)).toContainText(
    'The fictional seed catalog closes on Thursday.',
  );
  await expect(ordered.nth(1)).toHaveClass(/transcript-inline-cue/);
  await expect(ordered.nth(1)).toContainText(
    'Which seed varieties still need approval?',
  );
  await expect(ordered.nth(2)).toContainText(
    'We can finalize the counts right after this call.',
  );

  // Toggle off and back on.
  await toggle.click();
  await expect(toggle).toHaveAttribute('aria-pressed', 'false');
  await expect(panel.locator('.transcript-inline-cue')).toHaveCount(0);

  await toggle.click();
  await expect(toggle).toHaveAttribute('aria-pressed', 'true');
  await expect(panel.locator('.transcript-inline-cue')).toHaveCount(1);
});
