import { expect, test, type Page } from '@playwright/test';
import {
  collectSpeakerOptions,
  countTextMatches,
  filterTranscriptTurns,
  formatTranscriptFilterStatus,
  splitHighlightMatches,
} from '../src/lib/transcriptSearch';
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

test('splitHighlightMatches and countTextMatches handle case, repeats, and regex characters literally', () => {
  expect(splitHighlightMatches('Check Pump A and pump B.', 'pump')).toEqual([
    { text: 'Check ', match: false },
    { text: 'Pump', match: true },
    { text: ' A and ', match: false },
    { text: 'pump', match: true },
    { text: ' B.', match: false },
  ]);
  expect(countTextMatches('Check Pump A and pump B.', 'pump')).toBe(2);

  expect(
    splitHighlightMatches('Budget (Q2) is $100+ for [draft].', '(q2)'),
  ).toEqual([
    { text: 'Budget ', match: false },
    { text: '(Q2)', match: true },
    { text: ' is $100+ for [draft].', match: false },
  ]);
  expect(countTextMatches('Budget (Q2) is $100+ for [draft].', '$100+')).toBe(
    1,
  );
  expect(splitHighlightMatches('Plain line.', '   ')).toEqual([
    { text: 'Plain line.', match: false },
  ]);
  expect(countTextMatches('Plain line.', '   ')).toBe(0);
});

test('collectSpeakerOptions and filterTranscriptTurns preserve turn boundaries and combine filters cleanly', () => {
  const turns = groupTranscriptTurns([
    {
      id: 'l-1',
      atMs: 5_000,
      speaker: 'Priya',
      speakerId: 0,
      source: 'them',
      text: 'The fictional greenhouse sensor reads 21 degrees.',
    },
    {
      id: 'l-2',
      atMs: 9_000,
      speaker: 'Priya',
      speakerId: 0,
      source: 'them',
      text: 'Each sensor logs once a minute.',
    },
    {
      id: 'l-3',
      atMs: 18_000,
      speaker: 'You',
      source: 'you',
      text: 'I will check the north valve after lunch.',
    },
    {
      id: 'l-4',
      atMs: 22_000,
      speaker: 'You',
      source: 'you',
      isEcho: true,
      text: 'Each sensor logs once a minute.',
    },
    {
      id: 'l-5',
      atMs: 30_000,
      speaker: 'Marco',
      speakerId: 1,
      source: 'them',
      text: 'Let us calibrate the spare sensor tomorrow.',
    },
  ]);

  const speakers = collectSpeakerOptions(turns);
  expect(speakers).toEqual([
    { key: 'id:0', label: 'Priya', turnCount: 1 },
    { key: 'label:you', label: 'You', turnCount: 1 },
    { key: 'id:1', label: 'Marco', turnCount: 1 },
  ]);

  const queryOnly = filterTranscriptTurns(turns, {
    query: 'sensor',
    speakerKey: null,
  });
  expect(queryOnly.turns.map((t) => t.id)).toEqual(['l-1', 'l-4', 'l-5']);
  expect(queryOnly.matchCount).toBe(4);
  expect(
    formatTranscriptFilterStatus({
      query: 'sensor',
      speakerKey: null,
      matchCount: queryOnly.matchCount,
      shownTurns: queryOnly.turns.length,
    }),
  ).toBe('4 matches');

  const combined = filterTranscriptTurns(turns, {
    query: 'sensor',
    speakerKey: 'id:1',
  });
  expect(combined.turns.map((t) => t.id)).toEqual(['l-5']);
  expect(combined.matchCount).toBe(1);
  expect(
    formatTranscriptFilterStatus({
      query: 'sensor',
      speakerKey: 'id:1',
      matchCount: combined.matchCount,
      shownTurns: combined.turns.length,
    }),
  ).toBe('1 match');

  const noMatch = filterTranscriptTurns(turns, {
    query: 'valve',
    speakerKey: 'id:0',
  });
  expect(noMatch.turns).toEqual([]);
  expect(noMatch.matchCount).toBe(0);
  expect(
    formatTranscriptFilterStatus({
      query: 'valve',
      speakerKey: 'id:0',
      matchCount: noMatch.matchCount,
      shownTurns: noMatch.turns.length,
    }),
  ).toBe('No matches');
});

test('Saved Meeting supports Find in transcript, Speaker filter, Escape/Clear recovery, rename updates, and hides speaker filter for single speaker', async ({
  page,
}) => {
  await page.addInitScript(() => {
    const win = window as typeof window & { standInMeetings?: unknown[] };
    win.standInMeetings = [
      {
        title: 'Fictional greenhouse sensor review',
        startedAtMs: Date.UTC(2026, 4, 15, 14, 0),
        durationMs: 120_000,
        sources: 'both',
        notes: 'Confirm sensor calibration schedule.',
        speakerNames: { 0: 'Priya', 1: 'Marco' },
        transcript: [
          {
            atMs: 5_000,
            label: 'them',
            speakerId: 0,
            text: 'The fictional north sensor drifted by two degrees.',
          },
          {
            atMs: 11_000,
            label: 'them',
            speakerId: 0,
            text: 'We can swap that sensor before Friday.',
          },
          {
            atMs: 22_000,
            label: 'you',
            text: 'I will bring the brass gauge from the workshop.',
          },
          {
            atMs: 36_000,
            label: 'them',
            speakerId: 1,
            text: 'I already tagged the spare sensor on shelf three.',
          },
          {
            atMs: 52_000,
            label: 'them',
            speakerId: 0,
            text: 'Great, let us verify the irrigation timer after lunch.',
          },
        ],
        cues: [
          {
            atMs: 14_000,
            kind: 'You could ask',
            question: 'Who signs off on the Friday sensor swap?',
            evidence: 'We can swap that sensor before Friday.',
          },
        ],
      },
      {
        title: 'Fictional solo potting check',
        startedAtMs: Date.UTC(2026, 4, 16, 9, 0),
        durationMs: 45_000,
        sources: 'microphone',
        notes: '',
        transcript: [
          {
            atMs: 4_000,
            label: 'you',
            text: 'All seedling trays are watered for the weekend.',
          },
        ],
        cues: [],
      },
    ];
  });

  await openNative(page);
  await page.getByRole('button', { name: 'Meetings', exact: true }).click();
  await page
    .getByRole('button', { name: /^Fictional greenhouse sensor review/ })
    .click();

  const region = page.getByRole('region', { name: /Transcript \(5\)/ });
  const searchInput = region.getByRole('searchbox', {
    name: 'Find in transcript',
  });
  await expect(searchInput).toBeVisible();

  const speakerGroup = region.getByRole('group', {
    name: 'Filter by speaker',
  });
  await expect(speakerGroup).toBeVisible();
  await expect(
    speakerGroup.getByRole('button', { name: 'All speakers' }),
  ).toHaveAttribute('aria-pressed', 'true');
  await expect(
    speakerGroup.getByRole('button', { name: 'Priya' }),
  ).toBeVisible();
  await expect(speakerGroup.getByRole('button', { name: 'You' })).toBeVisible();
  await expect(
    speakerGroup.getByRole('button', { name: 'Marco' }),
  ).toBeVisible();

  // Search filters turns, highlights matches, keeps timestamps and inline cues toggle working.
  await searchInput.fill('SENSOR');
  await expect(region.locator('.transcript-search-count')).toHaveText(
    '3 matches',
  );
  await expect(region.locator('.transcript-segment')).toHaveCount(2);
  await expect(region.locator('mark.transcript-search-match')).toHaveCount(3);
  await expect(
    region.locator('.transcript-segment').first().locator('time').first(),
  ).toHaveText('0:05–0:11');

  const cueToggle = region.getByRole('button', { name: 'Show cues (1)' });
  await expect(region.locator('.transcript-inline-cue')).toHaveCount(1);
  await cueToggle.click();
  await expect(region.locator('.transcript-inline-cue')).toHaveCount(0);
  await cueToggle.click();
  await expect(region.locator('.transcript-inline-cue')).toHaveCount(1);

  // Escape inside the search input clears the query.
  await searchInput.focus();
  await page.keyboard.press('Escape');
  await expect(searchInput).toHaveValue('');
  await expect(region.locator('.transcript-segment')).toHaveCount(4);
  await expect(region.locator('mark.transcript-search-match')).toHaveCount(0);

  // Clear button clears the query and returns focus to search input.
  await searchInput.fill('workshop');
  await expect(region.locator('.transcript-search-count')).toHaveText(
    '1 match',
  );
  await region.getByRole('button', { name: 'Clear transcript search' }).click();
  await expect(searchInput).toHaveValue('');
  await expect(searchInput).toBeFocused();
  await expect(region.locator('.transcript-segment')).toHaveCount(4);

  // Speaker filter isolates one speaker in one click.
  const priyaButton = speakerGroup.getByRole('button', { name: 'Priya' });
  await priyaButton.click();
  await expect(priyaButton).toHaveAttribute('aria-pressed', 'true');
  await expect(region.locator('.transcript-search-count')).toHaveText(
    '2 turns',
  );
  await expect(region.locator('.transcript-segment')).toHaveCount(2);

  // Renaming the filtered speaker keeps the filter active and updates its label.
  await region.getByRole('button', { name: 'Rename Priya' }).first().click();
  const renameBox = region.getByRole('textbox', { name: 'Speaker 1 name' });
  await renameBox.fill('Priya Patel');
  await renameBox.press('Enter');
  await expect(
    speakerGroup.getByRole('button', { name: 'Priya Patel' }),
  ).toHaveAttribute('aria-pressed', 'true');
  await expect(region.locator('.transcript-segment')).toHaveCount(2);

  // Combined search + speaker filter with zero hits shows empty state and one-click Clear filters.
  await searchInput.fill('workshop');
  await expect(region.locator('.transcript-search-count')).toHaveText(
    'No matches',
  );
  const emptyState = region.locator('.transcript-filter-empty');
  await expect(emptyState).toBeVisible();
  await expect(emptyState).toContainText('No matching lines.');
  await emptyState.getByRole('button', { name: 'Clear filters' }).click();

  await expect(searchInput).toHaveValue('');
  await expect(searchInput).toBeFocused();
  await expect(
    speakerGroup.getByRole('button', { name: 'All speakers' }),
  ).toHaveAttribute('aria-pressed', 'true');
  await expect(region.locator('.transcript-segment')).toHaveCount(4);

  // Single-speaker meeting hides the speaker filter completely while keeping Find in transcript.
  await page.getByRole('button', { name: 'Back to meetings' }).click();
  await page
    .getByRole('button', { name: /^Fictional solo potting check/ })
    .click();
  const soloRegion = page.getByRole('region', { name: /Transcript \(1\)/ });
  await expect(
    soloRegion.getByRole('searchbox', { name: 'Find in transcript' }),
  ).toBeVisible();
  await expect(
    soloRegion.getByRole('group', { name: 'Filter by speaker' }),
  ).toHaveCount(0);
});
