import { expect, test } from '@playwright/test';
import { indexAac } from '../src/lib/indexAac';
import { syntheticTrack, durationMs } from './fixtures/variable-audio';

function frame(payload: number[], crc = false, rate = 8, channels = 1) {
  const n = payload.length + (crc ? 9 : 7);
  return [
    255,
    crc ? 240 : 241,
    64 | (rate << 2),
    (channels << 6) | (n >> 11),
    n >> 3,
    (n << 5) | 31,
    252,
    ...(crc ? [0, 0] : []),
    ...payload,
  ];
}
const first = frame([1, 2, 3]);
const second = frame([4, 5], true);
const wrap = (input: number[]) => indexAac(Uint8Array.from(input).buffer);
test('strips both headers, preserves compressed data, indexes each size and ignores an interrupted final frame', async () => {
  const complete = [...first, ...second];
  for (let count = 0; count < second.length; count++) {
    const blob = wrap([...complete, ...second.slice(0, count)]);
    expect(blob.type).toBe('audio/mp4');
    const out = Buffer.from(await blob.arrayBuffer());
    const data = out.indexOf('mdat') + 4;
    expect([...out.subarray(data, data + 5)]).toEqual([1, 2, 3, 4, 5]);
    expect(out.readUInt32BE(out.indexOf('stco') + 12)).toBe(data);
    const sizes = out.indexOf('stsz');
    expect([12, 16, 20].map((i) => out.readUInt32BE(sizes + i))).toEqual([
      2, 3, 2,
    ]);
  }
});
test('uses the input sample rate and channel count', async () => {
  const out = Buffer.from(await wrap(frame([1, 2], false, 3, 2)).arrayBuffer());
  const entry = out.indexOf('mp4a');
  expect(out.readUInt16BE(entry + 20)).toBe(2);
  expect(out.readUInt16BE(entry + 28)).toBe(48000);
  expect(out.readUInt32BE(out.indexOf('mdhd') + 16)).toBe(48000);
});
test('rejects empty input, broken framing, reserved rates, multiple blocks and format changes', () => {
  const changedProfile = [...first];
  changedProfile[2] ^= 64;
  const blocks = [...first];
  blocks[6] |= 1;
  for (const bad of [
    [],
    first.slice(0, 8),
    [...first, 0, ...second],
    frame([]),
    frame([1], false, 15),
    blocks,
    changedProfile,
    [...first, ...frame([1], false, 4)],
    [...first, ...frame([1], false, 8, 2)],
  ]) {
    expect(() => wrap(bad)).toThrow(/damaged/);
  }
});
test('indexed sample count and duration agree with the fictional audio.json manifest', async () => {
  for (const track of [0, 1]) {
    const input = syntheticTrack(track);
    const out = Buffer.from(
      await indexAac(Uint8Array.from(input).buffer).arrayBuffer(),
    );
    const header = out.indexOf('mdhd');
    const rate = out.readUInt32BE(header + 16);
    const samples = out.readUInt32BE(header + 20);
    expect((samples * 1000) / rate).toBe(durationMs);
    expect(out.readUInt32BE(out.indexOf('stsz') + 12) * 1024).toBe(samples);
  }
});
