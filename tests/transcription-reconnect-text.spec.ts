import { expect, test } from '@playwright/test';
import {
  transcriptionDropText,
  transcriptionReconnectText,
} from '../src/lib/transcription';

const reconnected =
  'Transcription by Deepgram reconnected once after a connection problem.';

test('a measured zero says no speech was lost', () => {
  expect(
    transcriptionReconnectText({
      provider: 'Deepgram',
      reconnects: 1,
      lostMs: 0,
    }),
  ).toBe(`${reconnected} No speech was lost.`);
});

test('a missing lost time is unknown', () => {
  expect(
    transcriptionReconnectText({ provider: 'Deepgram', reconnects: 1 }),
  ).toBe(`${reconnected} The amount of speech not transcribed is unknown.`);
});

test('lost time is said under and over a second', () => {
  expect(
    transcriptionReconnectText({
      provider: 'Deepgram',
      reconnects: 1,
      lostMs: 250,
    }),
  ).toBe(`${reconnected} Less than 1 s of speech was not transcribed.`);
  expect(
    transcriptionReconnectText({
      provider: 'Deepgram',
      reconnects: 3,
      lostMs: 2_400,
    }),
  ).toBe(
    'Transcription by Deepgram reconnected 3 times after a connection problem. About 2 s of speech was not transcribed.',
  );
});

test('with dropped audio a zero claims nothing and the drop notice stays', () => {
  const transcription = {
    provider: 'Deepgram',
    reconnects: 1,
    lostMs: 0,
    droppedAudio: true,
  };
  expect(transcriptionReconnectText(transcription)).toBe(reconnected);
  expect(transcriptionDropText(transcription)).toBe(
    'Some audio was not sent to Deepgram because the connection fell behind; lines from it are missing.',
  );
});

test('no reconnect or a stopped session says nothing', () => {
  expect(transcriptionReconnectText({ provider: 'Deepgram' })).toBeNull();
  expect(
    transcriptionReconnectText({
      provider: 'Deepgram',
      reconnects: 1,
      lostMs: 0,
      stopped: 'network',
    }),
  ).toBeNull();
  expect(transcriptionReconnectText(undefined)).toBeNull();
});
