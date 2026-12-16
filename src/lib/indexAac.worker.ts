import { frameIndex } from './indexAac';

self.onmessage = ({ data }: MessageEvent<ArrayBuffer>) => {
  try {
    const index = frameIndex(data);
    self.postMessage(index, { transfer: [data, index.offsets.buffer] });
  } catch (error) {
    self.postMessage(
      error instanceof Error
        ? error.message
        : 'Could not prepare this audio track.',
    );
  }
};
