import { appendFileSync, mkdirSync, readFileSync } from 'node:fs';
import { createServer, type Server } from 'node:http';
import type { AddressInfo } from 'node:net';
import { join } from 'node:path';
import { test, expect } from '@playwright/test';

// A file that Node has to go on with begins anew there, and nothing else in the results tells.
const log = () => join(test.info().project.outputDir, 'node-forms-starts.txt');
let server: Server;
let address = '';

test.beforeAll(async () => {
  mkdirSync(test.info().project.outputDir, { recursive: true });
  appendFileSync(log(), 'start ');
  server = createServer(async (request, response) => {
    const given = new Request('http://localhost/', { method: 'POST', headers: request.headers as any, body: request as any, duplex: 'half' } as any);
    const fields = [];
    for (const [name, value] of await given.formData()) {
      fields.push(typeof value === 'string' ? [name, value] : [name, value.name, value.type, await value.text()]);
    }
    response.setHeader('content-type', 'application/json');
    response.end(JSON.stringify({ type: request.headers['content-type']!.split(';')[0], fields }));
  });
  await new Promise<void>((resolve) => server.listen(0, '127.0.0.1', resolve));
  address = `http://127.0.0.1:${(server.address() as AddressInfo).port}/`;
});

test.afterAll(() => void server.close());

test('sends a form of Node without beginning anew', async ({ request }) => {
  const form = new FormData();
  form.append('title', 'é "quoted"');
  form.append('files', new File([Buffer.from('one')], 'a.txt', { type: 'text/plain' }));
  form.append('files', new File(['two'], 'b.pdf', { type: 'application/pdf' }));
  expect(await (await request.post(address, { multipart: form })).json()).toEqual({
    type: 'multipart/form-data',
    fields: [
      ['title', 'é "quoted"'],
      ['files', 'a.txt', 'text/plain', 'one'],
      ['files', 'b.pdf', 'application/pdf', 'two'],
    ],
  });
  const plain = new FormData();
  plain.append('tag', 'a&b');
  plain.append('tag', 'c d');
  expect(await (await request.post(address, { form: plain })).json()).toEqual({
    type: 'application/x-www-form-urlencoded',
    fields: [
      ['tag', 'a&b'],
      ['tag', 'c d'],
    ],
  });
  expect(readFileSync(log(), 'utf8')).toBe('start ');
});

test('sends a form with a large file without beginning anew', async ({ request }) => {
  const text = 'abc'.repeat(100_000);
  const form = new FormData();
  form.append('files', new File([Buffer.from(text)], 'large.txt', { type: 'text/plain' }));
  const { fields } = await (await request.post(address, { multipart: form })).json();
  expect(fields[0].slice(0, 3)).toEqual(['files', 'large.txt', 'text/plain']);
  expect(fields[0][3] === text).toBe(true);
  expect(readFileSync(log(), 'utf8')).toBe('start ');
});
