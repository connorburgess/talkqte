import assert from 'node:assert/strict';
import { readFileSync } from 'node:fs';
import { test } from 'node:test';
import {
  anthropicSystemPrompt,
  buildAnthropicParams,
} from './cue-lab-anthropic-core.mjs';
import { CONTRACT } from './cue-lab.mjs';
import {
  MAX_UTTERANCE_LINES,
  eventIds,
  unfinished,
  utteranceEvents,
  utteranceGroups,
} from './cue-utterances.mjs';

const fixture = JSON.parse(
  readFileSync(new URL('./fixtures/cue-utterances.json', import.meta.url)),
);

test('the join rule gives the pinned groups the app must also give', () => {
  // src-tauri/src/engine/evaluation/utterances.rs reads the same file.
  assert.ok(fixture.cases.length >= 10);
  assert.ok(fixture.cases.some((c) => c.groups.some((n) => n > 1)));
  assert.ok(fixture.cases.some((c) => c.groups.every((n) => n === 1)));
  for (const c of fixture.cases) {
    assert.deepEqual(utteranceGroups(c.lines), c.groups, c.name);
    assert.equal(
      c.groups.reduce((a, b) => a + b, 0),
      c.lines.length,
      c.name,
    );
    assert.ok(Math.max(...c.groups) <= MAX_UTTERANCE_LINES, c.name);
  }
});

test('closing punctuation ends a line even inside quotes', () => {
  assert.equal(unfinished('We ship on Friday.'), false);
  assert.equal(unfinished('Can you take it?" '), false);
  assert.equal(unfinished('Wait…'), false);
  assert.equal(unfinished('so the plan for the'), true);
  assert.equal(unfinished('the budget is 40k,'), true);
  assert.equal(unfinished(''), true);
});

test('joined events keep every line id, oldest first, and plain lines stay as they are', () => {
  const events = [
    { id: 'transcript:a', speaker: 'Speaker', text: 'so who will draft the' },
    { id: 'transcript:b', speaker: 'Speaker', text: 'fictional checklist?' },
    { id: 'transcript:c', speaker: 'Speaker', text: 'Robin can.' },
  ];
  const joined = utteranceEvents(events, [2, 1]);
  assert.equal(
    JSON.stringify(joined),
    '[{"ids":["transcript:a","transcript:b"],"speaker":"Speaker","text":"so who will draft the fictional checklist?"},{"id":"transcript:c","speaker":"Speaker","text":"Robin can."}]',
  );
  assert.deepEqual(
    joined.flatMap(eventIds),
    events.map((e) => e.id),
  );
  assert.deepEqual(utteranceEvents(events, [1, 1, 1]), events);
  assert.throws(() => utteranceEvents(events, [2]));
});

test('the two lab flags choose separable prompt variants; without them the prompt is unchanged', () => {
  const p = CONTRACT.prompts;
  assert.equal(p.liveCompact.split(p.ownershipRule).length, 2);
  const input = { events: [], existingCue: null };
  const base = anthropicSystemPrompt(input);
  const joined = anthropicSystemPrompt({ ...input, utterances: true });
  const owner = anthropicSystemPrompt({ ...input, ownerDateRule: true });
  const both = anthropicSystemPrompt({
    ...input,
    utterances: true,
    ownerDateRule: true,
  });
  assert.equal(joined, base + p.utterancesNote);
  assert.equal(owner, base.replace(p.ownershipRule, p.ownerDateRule));
  assert.equal(
    both,
    base.replace(p.ownershipRule, p.ownerDateRule) + p.utterancesNote,
  );
  assert.equal(base.includes(p.ownerDateRule), false);
  assert.equal(base.includes(p.utterancesNote), false);
  // With the running list on too, each flag still changes only its part.
  const list = anthropicSystemPrompt({ ...input, runningList: true });
  assert.equal(
    anthropicSystemPrompt({ ...input, runningList: true, ownerDateRule: true }),
    list.replace(p.ownershipRule, p.ownerDateRule),
  );
  // Only the exact value counts.
  assert.equal(
    anthropicSystemPrompt({ ...input, utterances: 1, ownerDateRule: 'true' }),
    base,
  );
  assert.equal(
    buildAnthropicParams('claude-haiku-5-5', { ...input, utterances: true })
      .system[0].text,
    joined,
  );
});
