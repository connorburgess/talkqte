import { indexAac } from './indexAac';

self.onmessage = ({ data }: MessageEvent<ArrayBuffer>) => {
  try {
    self.postMessage(indexAac(data));
  } catch (error) {
    self.postMessage(
      error instanceof Error
        ? error.message
        : 'Could not prepare this audio track.',
    );
  }
};
