import { readFileSync } from 'node:fs';

// Only 34 generated AAC-LC frames on disk. Each is frame 6 from encoding
// 8192 synthetic 16 kHz mono samples at 40 kbit/s: silence, sin(i*i), then
// sine pairs at 500/2500 + 125*i Hz and 62.5 Hz above. All tones repeat
// after an integer number of cycles per 1024 samples. No audio input.
const bank = readFileSync('tests/fixtures/audio/seek-bank.aac');
const frames: Buffer[] = [];
for (let i = 0; i < bank.length;) {
  const n = (bank.readUInt32BE(i + 2) >>> 5) & 8191;
  if (n < 8 || i + n > bank.length)
    throw new Error('Bad synthetic AAC fixture');
  frames.push(bank.subarray(i, i + n));
  i += n;
}

export const points = [64, 433, 904, 1351, 1816, 2280, 3040, 3552];
export const durationMs = 3_600_000;
export function syntheticTrack(track: number) {
  const sequence = Array.from({ length: durationMs / 64 }, (_, i) => {
    const dense =
      track === 0 ? i < 12000 || (i > 28000 && i < 36000) : i > 35000;
    return frames[Number(dense)];
  });
  points.forEach((seconds, index) => {
    const start = Math.round((seconds * 1000) / 64);
    const pitch = 2 + track * 16 + 2 * index;
    sequence.fill(frames[pitch], start - 8, start + 16);
    sequence.fill(frames[pitch + 1], start + 16, start + 40);
  });
  // A sustained, periodic pilot spanning seven scheduled joins. The two
  // tracks change pitch together at 1.024, 10.048 and 60.032 seconds.
  const first = (points[0] * 1000) / 64;
  const base = 2 + track * 16;
  sequence.fill(frames[base + 1], first + 16, first + 157);
  sequence.fill(frames[base], first + 157, first + 938);
  sequence.fill(frames[base + 1], first + 938, first + 970);
  // A different pitch straddles each join. Repeating a frame or
  // dropping one shifts a transition even if the pilot itself is periodic.
  for (let k = 1; k <= 7; k++) {
    const join = first + 130 * k;
    sequence.fill(frames[base + 2 * k], join - 1, join + 1);
  }
  sequence.fill(frames[base], sequence.length - 60);
  return Buffer.concat(sequence);
}
