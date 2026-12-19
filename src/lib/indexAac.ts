const rates = [
  96000, 88200, 64000, 48000, 44100, 32000, 24000, 22050, 16000, 12000, 11025,
  8000, 7350,
];

// The recorder writes AAC-LC with one 1024-sample block per ADTS frame.
function header(input: Uint8Array, pos: number) {
  if (
    pos + 7 > input.length ||
    input[pos] !== 255 ||
    (input[pos + 1] & 0xf6) !== 0xf0
  )
    return;
  const bytes = input[pos + 1] & 1 ? 7 : 9;
  const profile = (input[pos + 2] >>> 6) + 1;
  const rate = rates[(input[pos + 2] >>> 2) & 15];
  const channels = ((input[pos + 2] & 1) << 2) | (input[pos + 3] >>> 6);
  const size =
    ((input[pos + 3] & 3) << 11) |
    (input[pos + 4] << 3) |
    (input[pos + 5] >>> 5);
  if (size <= bytes || pos + size > input.length) return;
  const supported =
    profile === 2 &&
    rate &&
    rate <= 65535 &&
    (channels === 1 || channels === 2) &&
    (input[pos + 6] & 3) === 0;
  return { rate, channels, size, supported };
}

export function frameIndex(buffer: ArrayBuffer) {
  const input = new Uint8Array(buffer);
  const first = header(input, 0);
  if (!first)
    throw new Error('This audio track is damaged. Try another track.');
  if (!first.supported)
    throw new Error('This audio format is unsupported. Try another track.');
  const { rate, channels } = first;
  const offsets = [0];
  let pos = 0;
  while (pos < input.length) {
    const frame = header(input, pos);
    if (!frame?.supported || frame.rate !== rate || frame.channels !== channels)
      break;
    pos += frame.size;
    offsets.push(pos);
  }
  // Never splice over lost time. Look for later complete frames only to
  // distinguish a broken middle from a truncated or zero-filled tail.
  let interrupted = false;
  for (let i = pos + 1; i + 7 <= input.length; i++) {
    if (input[i] !== 255) continue;
    const candidate = header(input, i);
    if (
      candidate?.supported &&
      candidate.rate === rate &&
      candidate.channels === channels
    ) {
      interrupted = true;
      break;
    }
  }
  return {
    buffer,
    offsets: Uint32Array.from(offsets),
    rate,
    channels,
    interrupted,
  };
}
