import { EventEmitter, once } from 'node:events';
import { appendFileSync, mkdirSync, readFileSync } from 'node:fs';
import { createConnection } from 'node:net';
import { join } from 'node:path';
import { test, expect } from '@playwright/test';

// A file that Node has to go on with begins anew there, and nothing else in the results tells.
const log = () => join(test.info().project.outputDir, 'node-instance-starts.txt');

test.beforeAll(() => {
  mkdirSync(test.info().project.outputDir, { recursive: true });
  appendFileSync(log(), 'start ');
});

test('asks what something in Node is an instance of, without beginning anew', async () => {
  const [refused] = await once(createConnection({ port: 1, host: '127.0.0.1' }), 'error');
  expect([refused instanceof Error, refused instanceof AggregateError, refused instanceof EventEmitter]).toEqual([true, false, false]);
  const emitter = new EventEmitter();
  expect([emitter instanceof EventEmitter, emitter instanceof Object, emitter instanceof Error]).toEqual([true, true, false]);
  expect(readFileSync(log(), 'utf8')).toBe('start ');
});
