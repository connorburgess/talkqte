const rates = [
  96000, 88200, 64000, 48000, 44100, 32000, 24000, 22050, 16000, 12000, 11025,
  8000, 7350,
];
function damaged(): never {
  throw new Error(
    'This audio track is damaged or has an unsupported format. Try another track.',
  );
}

// The recorder writes AAC-LC with one 1024-sample block per ADTS frame.
export function frameIndex(buffer: ArrayBuffer) {
  const input = new Uint8Array(buffer);
  const offsets = [0];
  let pos = 0,
    rateIndex = -1,
    channels = 0,
    profile = 0;
  while (pos < input.length) {
    const left = input.length - pos;
    if (input[pos] !== 255 || (left > 1 && (input[pos + 1] & 0xf6) !== 0xf0))
      damaged();
    if (left < 7) break;
    const header = input[pos + 1] & 1 ? 7 : 9;
    const kind = (input[pos + 2] >>> 6) + 1;
    const rate = (input[pos + 2] >>> 2) & 15;
    const layout = ((input[pos + 2] & 1) << 2) | (input[pos + 3] >>> 6);
    const size =
      ((input[pos + 3] & 3) << 11) |
      (input[pos + 4] << 3) |
      (input[pos + 5] >>> 5);
    if (
      kind !== 2 ||
      !rates[rate] ||
      rates[rate] > 65535 ||
      (layout !== 1 && layout !== 2) ||
      (input[pos + 6] & 3) !== 0 ||
      size <= header
    )
      damaged();
    if (pos && (rateIndex !== rate || channels !== layout || profile !== kind))
      damaged();
    if (size > left) break; // A crash can interrupt the last frame.
    rateIndex = rate;
    channels = layout;
    profile = kind;
    if (offsets.length > 0x3fffff) damaged();
    pos += size;
    offsets.push(pos);
  }
  if (offsets.length === 1) damaged();
  return {
    buffer,
    offsets: Uint32Array.from(offsets),
    rate: rates[rateIndex],
    channels,
  };
}
