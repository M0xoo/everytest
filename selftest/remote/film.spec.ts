// The comparison of runs tells whole videos from broken ones.
import { readFileSync } from 'node:fs';
import { join } from 'node:path';
import { expect, test } from 'everytest';
import { filmed } from './film.mjs';

// a page that hardly changes, as EveryTest films it: no byte in it is 0xa3, which begins a picture only in other videos
const WHOLE = readFileSync(join(__dirname, 'whole.webm'));
const CLUSTER = WHOLE.indexOf(Buffer.from([0x1f, 0x43, 0xb6, 0x75]));

test('a small video is whole', () => {
  expect(filmed(WHOLE)).toBe('a video');
});

for (const [name, content] of Object.entries({
  'nothing': Buffer.alloc(0),
  'no video': Buffer.from('<!doctype html>'),
  'a video that is cut off': WHOLE.subarray(0, -100),
  'a video without its head': WHOLE.subarray(40),
  'the head alone': WHOLE.subarray(0, CLUSTER),
})) {
  test(`${name} is broken`, () => expect(filmed(content)).toBe(`a broken video of ${content.length} bytes`));
}
