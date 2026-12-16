// One unfragmented MP4 audio track. The entire compressed payload is a
// single chunk. stts gives the clock, stsz the exact byte size of each
// sample, and stco the start of the chunk. No PCM or disk copy is needed.
const rates = [
  96000, 88200, 64000, 48000, 44100, 32000, 24000, 22050, 16000, 12000, 11025,
  8000, 7350,
];
const bytes = (...values: number[]) => new Uint8Array(values);
const zeros = (count: number) => new Uint8Array(count);
const word = (v: number) => bytes(v >>> 8, v);
const uint = (v: number) => bytes(v >>> 24, v >>> 16, v >>> 8, v);
const text = (value: string) => new TextEncoder().encode(value);
type Data = Uint8Array<ArrayBuffer>;

function join(...parts: Data[]) {
  const out = zeros(parts.reduce((sum, part) => sum + part.length, 0));
  let offset = 0;
  for (const part of parts) {
    out.set(part, offset);
    offset += part.length;
  }
  return out;
}
function box(type: string, ...parts: Data[]) {
  const size = parts.reduce((sum, part) => sum + part.length, 8);
  return join(uint(size), text(type), ...parts);
}
function full(type: string, ...parts: Data[]) {
  return box(type, uint(0), ...parts);
}

// ISO/IEC 14496-1 descriptors. All descriptors here fit a one-byte length.
function descriptor(tag: number, ...parts: Data[]) {
  const data = join(...parts);
  return join(bytes(tag, data.length), data);
}
function sampleEntry(rateIndex: number, channels: number, profile: number) {
  const config = word((profile << 11) | (rateIndex << 7) | (channels << 3));
  const decoder = descriptor(
    4,
    bytes(0x40, 0x15),
    zeros(11),
    descriptor(5, config),
  );
  const es = descriptor(3, word(1), bytes(0), decoder, descriptor(6, bytes(2)));
  return box(
    'mp4a',
    zeros(6),
    word(1),
    zeros(8),
    word(channels),
    word(16),
    zeros(4),
    uint(rates[rateIndex] * 65536),
    full('esds', es),
  );
}

function movie(rate: number, entry: Data, sizes: Data, offset: number) {
  const count = sizes.length / 4;
  const duration = uint(count * 1024);
  const timing = join(zeros(8), uint(rate), duration);
  const matrix = join(
    uint(65536),
    zeros(12),
    uint(65536),
    zeros(12),
    uint(0x40000000),
  );
  const mvhd = full(
    'mvhd',
    timing,
    uint(65536),
    word(256),
    zeros(10),
    matrix,
    zeros(24),
    uint(2),
  );
  const tkhd = box(
    'tkhd',
    uint(7),
    zeros(8),
    uint(1),
    zeros(4),
    duration,
    zeros(12),
    word(256),
    zeros(2),
    matrix,
    zeros(8),
  );
  const mdhd = full('mdhd', timing, word(0x55c4), zeros(2)); // language und
  const handler = full('hdlr', zeros(4), text('soun'), zeros(12), bytes(0));
  const data = box('dinf', full('dref', uint(1), box('url ', uint(1))));
  const table = box(
    'stbl',
    full('stsd', uint(1), entry),
    full('stts', uint(1), uint(count), uint(1024)),
    full('stsc', uint(1), uint(1), uint(count), uint(1)),
    full('stsz', uint(0), uint(count), sizes),
    full('stco', uint(1), uint(offset)),
  );
  const media = box(
    'mdia',
    mdhd,
    handler,
    box('minf', full('smhd', zeros(4)), data, table),
  );
  return box('moov', mvhd, box('trak', tkhd, media));
}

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
    rateIndex,
    channels,
    profile,
  };
}

export function indexAac(buffer: ArrayBuffer): Blob {
  const { offsets, rateIndex, channels, profile } = frameIndex(buffer);
  const input = new Uint8Array(buffer);
  const sizes: number[] = [];
  let written = 0;
  for (let i = 1; i < offsets.length; i++) {
    const pos = offsets[i - 1];
    const start = pos + (input[pos + 1] & 1 ? 7 : 9);
    sizes.push(offsets[i] - start);
    input.copyWithin(written, start, offsets[i]);
    written += offsets[i] - start;
  }
  const table = new DataView(new ArrayBuffer(sizes.length * 4));
  sizes.forEach((size, i) => table.setUint32(i * 4, size));
  const file = box('ftyp', text('M4A '), uint(0), text('isommp42'));
  const metadata = movie(
    rates[rateIndex],
    sampleEntry(rateIndex, channels, profile),
    new Uint8Array(table.buffer),
    file.length + 8,
  );
  return new Blob(
    [
      file,
      uint(written + 8),
      text('mdat'),
      input.subarray(0, written),
      metadata,
    ],
    { type: 'audio/mp4' },
  );
}
