import assert from 'node:assert/strict';
import { readFileSync } from 'node:fs';
import { test } from 'node:test';
import { buildAnthropicParams } from './cue-lab-anthropic-core.mjs';
import { CONTRACT } from './cue-lab.mjs';
import {
  RUNNING_LIST_INPUT_BYTES,
  runningListEvents,
  runningListWorthy,
} from './cue-running-list.mjs';

const read = (name) =>
  JSON.parse(readFileSync(new URL(`./fixtures/${name}`, import.meta.url)));
const fixture = read('cue-running-list.json');
const make = (events) => ({ events, existingCue: null, runningList: true });

test('the phrase rules give the pinned answers the app must also give', () => {
  // src-tauri/src/engine/evaluation/tests/running_list_tests.rs reads the
  // same file.
  assert.ok(fixture.phrases.some((c) => c.worthy));
  assert.ok(fixture.phrases.some((c) => !c.worthy));
  for (const { text, worthy } of fixture.phrases)
    assert.equal(runningListWorthy(text), worthy, JSON.stringify(text));
});

test('the lab builds exactly the pinned running-list requests', () => {
  for (const c of fixture.requests) {
    const input = runningListEvents(c.lines, c.asOfMs, make);
    assert.equal(JSON.stringify(input), c.input, c.id);
    assert.ok(Buffer.byteLength(c.input) <= RUNNING_LIST_INPUT_BYTES, c.id);
    // Plain events as today, plus the field that chooses the stricter
    // reminder rule; sent verbatim by the API route.
    assert.equal(input.runningList, true);
    const params = buildAnthropicParams('claude-haiku-5-5', input);
    assert.equal(params.messages[0].content, c.input);
    const p = CONTRACT.prompts;
    assert.ok(params.system[0].text.includes(p.runningListReminderRule));
    assert.equal(params.system[0].text.includes(p.reminderRule), false);
  }
});

test('the running list adds nothing to small talk and keeps time order', () => {
  const byId = Object.fromEntries(fixture.requests.map((c) => [c.id, c]));
  const ids = (id) => JSON.parse(byId[id].input).events.map((e) => e.id);
  assert.deepEqual(ids('small-talk-adds-nothing'), ['transcript:line-4']);
  assert.deepEqual(ids('cap-and-commitment-minutes-apart'), [
    'transcript:line-1',
    'transcript:line-4',
  ]);
  const eight = ids('newest-eight-of-twelve');
  assert.equal(eight.length, 9);
  assert.equal(eight[0], 'transcript:line-5');
  assert.equal(ids('byte-pressure-drops-oldest')[0], 'transcript:line-4');
  // A qualifying line still under 18 seconds is fresh, never listed twice.
  assert.deepEqual(ids('fresh-qualifying-lines-are-not-repeated'), [
    'transcript:line-1',
    'transcript:line-2',
    'transcript:line-3',
  ]);
});

test('the usefulness case minutes apart is reachable only with the running list', () => {
  const c = read('cue-usefulness.json').cases.find((x) => x.runningList);
  const lines = c.speech.map((text, i) => ({
    id: `transcript:line-${i + 1}`,
    atMs: c.atSeconds[i] * 1000,
    text,
  }));
  const asOf = lines.at(-1).atMs;
  const on = runningListEvents(lines, asOf, make).events.map((e) => e.id);
  assert.deepEqual(on, c.decision.sourceIds);
  const off = lines
    .slice(-6)
    .filter((l) => asOf - l.atMs < 18_000)
    .map((l) => l.id);
  assert.equal(
    c.decision.sourceIds.every((id) => off.includes(id)),
    false,
  );
});
