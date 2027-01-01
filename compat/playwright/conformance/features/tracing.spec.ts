import { readFileSync } from 'fs';
import { createServer } from 'http';
import type { AddressInfo } from 'net';

import { expect, test } from '@playwright/test';

const PAGE = `<link rel="stylesheet" href="a.css"><input id="a" value="x">
<button onclick="document.title = 1; console.log('hey', { a: 1 })">Go</button>
<iframe srcdoc="<b>in</b>"></iframe><div id="h"></div>
<script>h.attachShadow({ mode: 'open' }).innerHTML = '<i>s</i>'</script>`;

const server = createServer((request, response) => {
  const isStyle = request.url!.endsWith('.css');
  response.setHeader('content-type', isStyle ? 'text/css' : 'text/html');
  response.end(isStyle ? 'body { color: red }' : PAGE);
});
test.beforeAll(() => void server.listen(0));
test.afterAll(() => void server.close());

test('keeps what happened in an archive', async ({ context, page }, info) => {
  await context.tracing.start({ screenshots: true, snapshots: true, sources: true, title: 'mine' });
  await page.goto(`http://localhost:${(server.address() as AddressInfo).port}/`);
  await context.tracing.group('grouped');
  await page.locator('#a').fill('hello');
  await page.getByRole('button').click();
  await context.tracing.groupEnd();
  await expect(page.locator('#a')).toHaveValue('hello');
  await expect(page.locator('#nope').click({ timeout: 100 })).rejects.toThrow();
  const path = info.outputPath('trace.zip');
  await context.tracing.stop({ path });
  const archive = readFileSync(path);
  for (const name of ['trace.trace', 'trace.network', 'trace.stacks', 'resources/', 'screencast/', 'src/', '.css']) {
    expect(archive.includes(name), name).toBe(true);
  }
});

test('comes in chunks', async ({ context, page }, info) => {
  await context.tracing.start({ snapshots: true });
  await page.goto('data:text/html,one');
  await context.tracing.stopChunk({ path: info.outputPath('one.zip') });
  await page.goto('data:text/html,unseen');
  await context.tracing.startChunk({ title: 'second' });
  await page.goto('data:text/html,two');
  await context.tracing.stopChunk({ path: info.outputPath('two.zip') });
  await context.tracing.startChunk();
  await context.tracing.stopChunk();
  await context.tracing.stop();
  expect(readFileSync(info.outputPath('one.zip')).length).toBeGreaterThan(500);
  expect(readFileSync(info.outputPath('two.zip')).length).toBeGreaterThan(500);
});

test('says what is wrong with the order', async ({ context }, info) => {
  await expect(context.tracing.startChunk()).rejects.toThrow('Must start tracing before starting a new chunk');
  await context.tracing.stopChunk();
  await expect(context.tracing.stopChunk({ path: info.outputPath('none.zip') })).rejects.toThrow(
    'Must start tracing before stopping',
  );
  await context.tracing.start();
  await expect(context.tracing.start()).rejects.toThrow('Tracing has been already started');
  await context.tracing.stop();
  await context.tracing.stop();
});
