import { expect, test } from '@playwright/test';
import {
  groupTranscriptTurns,
  turnReplay,
  availableAudioEndMs,
} from '../src/lib/transcriptTurns';

const line = (id: string, atMs: number, endMs?: number) => ({
  id,
  atMs,
  endMs,
  speaker: 'Speaker 1',
  speakerId: 0,
  text: 'Fictional garden rota.',
});

test('group replay includes the complete final utterance and known overlap without padding', () => {
  const [turn] = groupTranscriptTurns([
    line('a', 10_000, 29_000),
    line('b', 20_000, 28_000),
  ]);
  expect(turn.lines.map((l) => l.id)).toEqual(['a', 'b']);
  expect(turn.spokenEndMs).toBe(29_000);
  expect(turnReplay(turn, 24_000, 60_000)).toEqual({
    endMs: 29_000,
    approximate: false,
  });
});

test('one missing or invalid end makes a whole group approximate without losing text', () => {
  for (const end of [
    undefined,
    NaN,
    Infinity,
    19_999,
    Number.MAX_SAFE_INTEGER + 1,
  ]) {
    const [turn] = groupTranscriptTurns([
      line('a', 10_000, 15_000),
      line('b', 20_000, end),
    ]);
    expect(turn.lines).toHaveLength(2);
    expect(turn.spokenEndMs).toBeNull();
    expect(turnReplay(turn, 40_000, 60_000)).toEqual({
      endMs: 40_000,
      approximate: true,
    });
  }
});

test('long and final single segments use their reported ends without twelve or four second caps', () => {
  const [turn] = groupTranscriptTurns([line('a', 20_000, 38_000)]);
  expect(turnReplay(turn, null, 60_000)).toEqual({
    endMs: 38_000,
    approximate: false,
  });
});

test('legacy replay is bounded by next group or validated audio extent and otherwise unavailable', () => {
  const [turn] = groupTranscriptTurns([line('a', 10_000), line('b', 20_000)]);
  expect(turnReplay(turn, 45_000, 60_000)).toEqual({
    endMs: 45_000,
    approximate: true,
  });
  expect(turnReplay(turn, null, 60_000)).toEqual({
    endMs: 60_000,
    approximate: true,
  });
  expect(turnReplay(turn, null, null).endMs).toBeNull();
  expect(turnReplay(turn, 19_000, 60_000).endMs).toBeNull();
});

test('legacy audio bounds refuse invalid metadata and checked offset overflow', () => {
  expect(
    availableAudioEndMs([
      { offsetMs: 10_000, tracks: [{ durationMs: 50_000 }] },
    ]),
  ).toBe(60_000);
  for (const durationMs of [NaN, Infinity, -1, Number.MAX_SAFE_INTEGER]) {
    expect(
      availableAudioEndMs([{ offsetMs: 10_000, tracks: [{ durationMs }] }]),
    ).toBeNull();
  }
  expect(availableAudioEndMs([])).toBeNull();
});
