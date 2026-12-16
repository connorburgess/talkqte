import { expect, test } from '@playwright/test';
import { frameIndex } from '../src/lib/indexAac';
import { syntheticTrack, durationMs } from './fixtures/variable-audio';

function frame(payload: number[], crc = false, rate = 8, channels = 1) {
  const n = payload.length + (crc ? 9 : 7);
  return [
    255,
    crc ? 240 : 241,
    64 | (rate << 2),
    (channels << 6) | (n >> 11),
    n >> 3,
    ((n & 7) << 5) | 31,
    252,
    ...(crc ? [0, 0] : []),
    ...payload,
  ];
}
const first = frame([1, 2, 3]);
const second = frame([4, 5], true);
const wrap = (input: number[]) => frameIndex(Uint8Array.from(input).buffer);
test('recognizes both headers, preserves compressed data, indexes each size and ignores an interrupted final frame', async () => {
  const complete = [...first, ...second];
  for (let count = 0; count < second.length; count++) {
    const { buffer, offsets } = wrap([...complete, ...second.slice(0, count)]);
    expect([...offsets]).toEqual([0, first.length, complete.length]);
    expect([...new Uint8Array(buffer, 0, complete.length)]).toEqual(complete);
  }
});
test('uses the input sample rate and channel count', () => {
  expect(wrap(frame([1, 2], false, 3, 2))).toMatchObject({
    rate: 48000,
    channels: 2,
  });
});
test('rejects an unreadable first frame or unsupported format', () => {
  const changedProfile = [...first];
  changedProfile[2] ^= 64;
  const blocks = [...first];
  blocks[6] |= 1;
  for (const bad of [
    [],
    first.slice(0, 8),

    frame([]),
    frame([1], false, 15),
    blocks,
    changedProfile,
  ]) {
    expect(() => wrap(bad)).toThrow(/damaged|unsupported/);
  }
});
test('indexed sample count and duration agree with the fictional audio.json manifest', async () => {
  for (const track of [0, 1]) {
    const input = syntheticTrack(track);
    const { rate, offsets, channels } = frameIndex(
      Uint8Array.from(input).buffer,
    );
    expect([rate, channels]).toEqual([16000, 1]);
    expect(((offsets.length - 1) * 1024 * 1000) / rate).toBe(durationMs);
  }
});

test('damage preserves readable frames and distinguishes a bad tail from a broken middle', () => {
  for (const tail of [
    [0, 0, 0],
    [17, 255, 0],
    frame([1], false, 4),
    frame([1], false, 8, 2),
  ]) {
    const prefix = wrap([...first, ...tail]);
    expect([...prefix.offsets]).toEqual([0, first.length]);
    expect(prefix.interrupted).toBe(false);
    const middle = wrap([...first, ...tail, ...second]);
    expect([...middle.offsets]).toEqual([0, first.length]);
    expect(middle.interrupted).toBe(true);
  }
  expect(() => wrap(frame([1], false, 0))).toThrow(/unsupported/);
});
